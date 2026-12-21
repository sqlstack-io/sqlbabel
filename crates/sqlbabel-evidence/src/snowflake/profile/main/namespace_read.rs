//! Metadata derived solely from an isolated database declaration and its local changes.

use crate::snowflake::profile::constants::{DATABASE, LIMIT, RETENTION};
use crate::snowflake::profile::models::{NamespaceRead, SnowflakeEvidence};

fn comment<'a>(step: &'a str, prefix: &str) -> Option<&'a str> {
    let value = step
        .strip_prefix(prefix)?
        .strip_prefix(" COMMENT = '")?
        .strip_suffix('\'')?;
    value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b' ')
        .then_some(value)
}

fn extension<'a>(
    kind: &str,
    target: &str,
    steps: &[&str],
    query: &str,
) -> Option<NamespaceRead<'a>> {
    if query
        != format!(
            r#"SHOW PARAMETERS LIKE '{LIMIT}' IN {kind} {target} ->> SELECT "key", IFF("level" = '{kind}', "value", NULL) AS "override" FROM $1 WHERE "key" = '{LIMIT}'"#
        )
    {
        return None;
    }
    let [set, rest @ ..] = steps else { return None };
    let value = set.strip_prefix(&format!("ALTER {kind} {target} SET {LIMIT} = "))?;
    let days = match value {
        "0" => 0,
        "1" => 1,
        _ => return None,
    };
    match rest {
        [] => Some(NamespaceRead::Extension(Some(days))),
        [unset] if *unset == format!("ALTER {kind} {target} UNSET {LIMIT}") => {
            Some(NamespaceRead::Extension(None))
        }
        _ => None,
    }
}

/// Bind the read and every change to the database created by the first statement.
pub fn namespace_read<'a>(steps: &[&'a str], query: &str) -> Option<NamespaceRead<'a>> {
    let [create, rest @ ..] = steps else {
        return None;
    };
    let db = create
        .strip_prefix("CREATE TRANSIENT DATABASE ")?
        .strip_suffix(RETENTION)?;
    if db != DATABASE && !SnowflakeEvidence::local_name(db) {
        return None;
    }
    if query
        == format!(
            r#"SHOW DATABASES LIKE '{db}' ->> SELECT "options", "retention_time", "comment" FROM $1 WHERE "name" = '{db}'"#
        )
    {
        let label = match rest {
            [] => "",
            [alter] => comment(
                alter,
                &format!("CREATE OR ALTER TRANSIENT DATABASE {db}{RETENTION}"),
            )?,
            _ => return None,
        };
        return Some(NamespaceRead::Database(label));
    }
    let [schema, changes @ ..] = rest else {
        return None;
    };
    if let Some(policy) = schema.strip_prefix(&format!("CREATE FEATURE POLICY {db}.PUBLIC.")) {
        let policy = policy.strip_suffix(" BLOCKED_OBJECT_TYPES_FOR_CREATION = (TASKS)")?;
        let [set, after @ ..] = changes else {
            return None;
        };
        if !SnowflakeEvidence::local_name(policy)
            || *set != format!("ALTER DATABASE {db} SET FEATURE POLICY {db}.PUBLIC.{policy}")
            || query
                != format!(
                    "SELECT COUNT(*) AS N, MAX(POLICY_NAME) AS RULE_NAME FROM TABLE({db}.INFORMATION_SCHEMA.POLICY_REFERENCES(POLICY_NAME => '{db}.PUBLIC.{policy}'))"
                )
        {
            return None;
        }
        return match after {
            [] => Some(NamespaceRead::FeaturePolicy(Some(policy))),
            [unset] if *unset == format!("ALTER DATABASE {db} UNSET FEATURE POLICY") => {
                Some(NamespaceRead::FeaturePolicy(None))
            }
            _ => None,
        };
    }
    if !schema.starts_with("CREATE TRANSIENT SCHEMA ") {
        return extension("DATABASE", db, rest, query);
    }
    let (name, _) = schema
        .strip_prefix(&format!("CREATE TRANSIENT SCHEMA {db}."))?
        .split_once(' ')?;
    if !SnowflakeEvidence::local_name(name) || matches!(name, "PUBLIC" | "INFORMATION_SCHEMA") {
        return None;
    }
    let target = format!("{db}.{name}");
    let declared = comment(
        schema,
        &format!("CREATE TRANSIENT SCHEMA {target}{RETENTION}"),
    )?;
    if query
        == format!(
            r#"SHOW SCHEMAS IN DATABASE {db} ->> SELECT "name", "options", "comment" FROM $1 WHERE "name" = '{name}'"#
        )
    {
        let alter = format!("ALTER SCHEMA {target}");
        let (label, managed) = match changes {
            [] => (declared, false),
            [change] if *change == format!("{alter} ENABLE MANAGED ACCESS") => (declared, true),
            [change] => (
                comment(change, &format!("{alter} SET")).or_else(|| {
                    comment(
                        change,
                        &format!("CREATE OR ALTER TRANSIENT SCHEMA {target}{RETENTION}"),
                    )
                })?,
                false,
            ),
            _ => return None,
        };
        return Some(NamespaceRead::Schema {
            name,
            comment: label,
            managed,
        });
    }
    if changes.is_empty()
        && query
            == format!(
                r#"DESC DATABASE {db} ->> SELECT "name", "kind" FROM $1 WHERE "name" <> 'INFORMATION_SCHEMA' ORDER BY "name""#
            )
    {
        return Some(NamespaceRead::Schemas(name));
    }
    if let [table] = changes
        && query
            == format!(r#"DESC SCHEMA {target} ->> SELECT "name", "kind" FROM $1 ORDER BY "name""#)
    {
        let table = table
            .strip_prefix(&format!("CREATE TABLE {target}."))?
            .strip_suffix(" (ID INT)")?;
        return SnowflakeEvidence::local_name(table).then_some(NamespaceRead::Table(table));
    }
    extension("SCHEMA", &target, changes, query)
}
