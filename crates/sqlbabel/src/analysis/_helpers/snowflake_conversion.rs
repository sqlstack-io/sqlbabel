//! Snowflake result types and isolated replay of Snowflake's local integer table and view fixtures.

use sqlbabel_convert::snowflake::analysis::models::Analysis;
use sqlbabel_evidence::cases::models::{CatalogueKind, LoadedCase};
use sqlbabel_evidence::constants::NO_EFFECT_RULE;
use sqlbabel_evidence::dialects::types::EvidenceProfile;
use sqlbabel_evidence::snowflake::profile::models::SnowflakeEvidence;
use sqlbabel_evidence::verify::models::EffectConversion;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::analysis::constants::{STATEMENT_REFUSAL, VIEW};
use crate::analysis::main::local_script::local_script;
use crate::analysis::models::{LocalRelation, LocalSequence};
use std::collections::BTreeMap;

/// Resolve a local CREATE, refusing LIKE and CLONE when CTAS would lose a NOT NULL constraint.
pub(crate) fn local_relation<'a>(
    sql: &'a str,
    words: &[&'a str],
    objects: &BTreeMap<&str, LocalRelation<'a>>,
) -> Option<LocalRelation<'a>> {
    match words {
        ["CREATE", "TABLE", _, "CLONE", source] => {
            let from = objects.get(source)?;
            (from.view_source.is_none() && !from.not_null && from.default_column.is_none()).then(
                || LocalRelation {
                    columns: from.columns.clone(),
                    view_source: None,
                    not_null: false,
                    default_column: None,
                },
            )
        }
        [
            "CREATE",
            kind,
            _,
            "AS",
            "SELECT",
            "*",
            "FROM",
            source,
            limit @ ..,
        ] => {
            let from = objects.get(source)?;
            if !limit.is_empty()
                && (from.not_null || from.view_source.is_some() || from.default_column.is_some())
            {
                return None;
            }
            Some(LocalRelation {
                columns: from.columns.clone(),
                view_source: (*kind == VIEW).then_some(*source),
                not_null: false,
                default_column: None,
            })
        }
        ["CREATE", "TABLE", _, ..] | ["CREATE", "OR", "ALTER", "TABLE", _, ..] => {
            let (_, definitions) = sql.split_once(" (")?;
            let mut columns = Vec::new();
            let mut default_column = None;
            for definition in definitions.split(", ") {
                let (column, details) = definition.split_once(' ')?;
                if columns.contains(&column) {
                    return None;
                }
                if details.contains(" DEFAULT ") {
                    default_column = Some(column);
                }
                columns.push(column);
            }
            Some(LocalRelation {
                columns,
                view_source: None,
                not_null: definitions.contains(" NOT NULL"),
                default_column,
            })
        }
        _ => None,
    }
}

/// Replay only the statements checked by the recording profile.
pub(crate) fn snowflake_effect_conversion(case: &LoadedCase) -> EffectConversion {
    let refused = || EffectConversion::Refused {
        reasons: vec![NO_EFFECT_RULE.to_owned()],
        constructs: vec![STATEMENT_REFUSAL.to_owned()],
    };
    let Some(effect) = &case.effect else {
        return refused();
    };
    if effect.returning
        || !case.setup_sql.is_empty()
        || !case.overrides.is_empty()
        || !case.functions.is_empty()
    {
        return refused();
    }
    let source: Vec<&str> = case
        .setup
        .iter()
        .chain(&effect.statements)
        .map(String::as_str)
        .collect();
    let converted = if effect
        .state
        .iter()
        .any(|probe| probe.table.is_some() || probe.catalogue == Some(CatalogueKind::Sequences))
    {
        local_script(&source.join(";\n"), source.len())
    } else {
        source
            .into_iter()
            .map(|sql| {
                let sql = local_sql(sql)?;
                (!sql.contains(" CLONE ") && !sql.contains(" SWAP WITH ")).then_some(sql)
            })
            .collect()
    };
    let Some(mut setup) = converted else {
        return refused();
    };
    let statements = setup.split_off(case.setup.len());
    let probes = effect
        .state
        .iter()
        .map(|probe| match (probe.catalogue, probe.table.as_deref()) {
            (Some(CatalogueKind::Sequences), None) => {
                let names = probe.names.iter().map(|name| format!("'{}'", name.replace('\'', "''"))).collect::<Vec<_>>().join(", ");
                // Only untouched ORDER sequences enter the script. Never advance one to read it.
                Ok(format!(
                    "SELECT LOWER(sequence_name) AS name, start_value::VARCHAR AS start_value, increment_by::VARCHAR AS increment, \
                     CASE WHEN last_value IS NULL THEN start_value ELSE last_value + increment_by END::VARCHAR AS next_value, 'YES' AS ordered, comment \
                     FROM duckdb_sequences() WHERE database_name = current_database() AND schema_name = current_schema() AND LOWER(sequence_name) IN ({names}) ORDER BY 1"
                ))
            }
            (Some(CatalogueKind::Comments), Some(table)) => {
                let name = table.replace('\'', "''").to_ascii_lowercase();
                Ok(format!(
                    "SELECT '' AS name, comment AS description FROM duckdb_tables() WHERE schema_name = CURRENT_SCHEMA() AND LOWER(table_name) = '{name}' AND comment IS NOT NULL \
                     UNION ALL SELECT '', comment FROM duckdb_views() WHERE schema_name = CURRENT_SCHEMA() AND LOWER(view_name) = '{name}' AND comment IS NOT NULL \
                     UNION ALL SELECT LOWER(column_name), comment FROM duckdb_columns() WHERE schema_name = CURRENT_SCHEMA() AND LOWER(table_name) = '{name}' AND comment IS NOT NULL ORDER BY 1, 2"
                ))
            }
            _ => SnowflakeEvidence.probe_sql(probe),
        })
        .collect::<Result<Vec<_>, _>>();
    match probes {
        Ok(probes) => EffectConversion::Converted {
            setup,
            statements,
            probes,
            provenance: Box::default(),
        },
        Err(_) => refused(),
    }
}

/// Check writes against the current columns, including after a rename or swap.
pub(crate) fn local_write(
    sql: &str,
    words: &[&str],
    objects: &BTreeMap<&str, LocalRelation<'_>>,
) -> Option<()> {
    let table = |name: &str| objects.get(name).filter(|item| item.view_source.is_none());
    match words {
        ["COMMENT", "ON", "COLUMN", target, "IS", ..] => {
            let (name, column) = target.split_once('.')?;
            table(name)?.columns.contains(&column).then_some(())
        }
        ["COMMENT", "ON", kind, name, "IS", ..] => {
            ((*kind == VIEW) == objects.get(name)?.view_source.is_some()).then_some(())
        }
        ["INSERT", "INTO", name, column, "VALUES", _] => {
            let column = column.strip_prefix('(')?.strip_suffix(')')?;
            let target = table(name)?;
            (!target.not_null && target.columns.contains(&column)).then_some(())
        }
        ["INSERT", "INTO", name, ..] if sql.split(',').count() == table(name)?.columns.len() => {
            Some(())
        }
        ["UPDATE", name, "SET", column, "=", _, "WHERE", key, ..]
            if table(name)?.columns.contains(column) && table(name)?.columns.contains(key) =>
        {
            Some(())
        }
        ["DELETE", "FROM", name, "WHERE", key, ..] if table(name)?.columns.contains(key) => {
            Some(())
        }
        ["TRUNCATE", "TABLE", name] if table(name).is_some() => Some(()),
        _ => None,
    }
}

/// Exchange two local table shapes. The grammar excludes the temporary name's leading underscore.
pub(crate) fn swap_tables<'a>(
    mut objects: BTreeMap<&'a str, LocalRelation<'a>>,
    name: &'a str,
    other: &'a str,
) -> Option<(BTreeMap<&'a str, LocalRelation<'a>>, String)> {
    if name == other
        || objects.get(name)?.view_source.is_some()
        || objects.get(other)?.view_source.is_some()
    {
        return None;
    }
    let left = objects.remove(name)?;
    let right = objects.insert(other, left)?;
    objects.insert(name, right);
    Some((
        objects,
        format!(
            "BEGIN TRANSACTION; ALTER TABLE {name} RENAME TO __sqlbabel_swap; ALTER TABLE {other} RENAME TO {name}; ALTER TABLE __sqlbabel_swap RENAME TO {other}; COMMIT"
        ),
    ))
}

/// Require the closed grammar to find the same statement boundaries as the parser.
pub(crate) fn local_statements(sql: &str, count: usize) -> Option<Vec<String>> {
    let mut statements = Vec::with_capacity(count);
    let mut transaction = false;
    for statement in sql.trim_end().trim_end_matches(';').split(';') {
        let command = statement.trim().to_ascii_uppercase();
        let converted = match command.as_str() {
            "BEGIN" | "BEGIN TRANSACTION" | "START TRANSACTION"
                if !transaction && !statements.is_empty() =>
            {
                transaction = true;
                "BEGIN TRANSACTION".to_owned()
            }
            "COMMIT" | "ROLLBACK" if transaction => {
                transaction = false;
                command
            }
            _ if !transaction && SnowflakeEvidence::source_statement(statement.trim()) => {
                let (head, value) = statement
                    .trim()
                    .split_once('\'')
                    .map_or((statement.trim(), "NULL".to_owned()), |(head, text)| {
                        (head, format!("'{text}"))
                    });
                let head = head.to_ascii_uppercase();
                match head.split_ascii_whitespace().collect::<Vec<_>>().as_slice() {
                    ["INSERT", "ALL" | "FIRST", ..] | ["MERGE", ..] => head,
                    ["CREATE", "OR", "ALTER", "VIEW", ..] => {
                        local_sql(&head.replacen("CREATE OR ALTER", "CREATE", 1))?
                    }
                    ["CREATE", "OR", "ALTER", "TABLE", ..] => local_sql(&head.replacen(
                        "CREATE OR ALTER",
                        "CREATE",
                        1,
                    ))?
                    .replacen("CREATE TABLE", "CREATE OR ALTER TABLE", 1),
                    ["CREATE", "TABLE", _, ..] if head.contains(" DEFAULT ") => {
                        let (prefix, value) = head.split_once(" DEFAULT ")?;
                        let value = value.strip_suffix(')')?.parse::<i64>().ok()?;
                        let plain = local_sql(&format!("{prefix})"))?;
                        format!("{} DEFAULT {value})", plain.strip_suffix(')')?)
                    }
                    ["INSERT", "INTO", name, column, "VALUES", literal] => {
                        let column = column.strip_prefix('(')?.strip_suffix(')')?;
                        format!("INSERT INTO \"{name}\" (\"{column}\") VALUES {literal}")
                    }
                    [
                        "ALTER",
                        "TABLE",
                        name,
                        "ALTER",
                        "COLUMN",
                        column,
                        "DROP",
                        "DEFAULT",
                    ] => format!("ALTER TABLE \"{name}\" ALTER COLUMN \"{column}\" DROP DEFAULT"),
                    ["CREATE" | "ALTER" | "DROP", "SEQUENCE", ..]
                    | ["CREATE", "OR", "ALTER", "SEQUENCE", ..] => {
                        if value == "NULL" {
                            head
                        } else {
                            format!("{head}{value}")
                        }
                    }
                    [
                        "ALTER",
                        kind @ ("TABLE" | "VIEW"),
                        name,
                        "SET",
                        "COMMENT",
                        "=",
                    ]
                    | ["ALTER", kind @ ("TABLE" | "VIEW"), name, "UNSET", "COMMENT"]
                    | ["COMMENT", "ON", kind @ "TABLE", name, "IS"] => {
                        format!("COMMENT ON {kind} \"{name}\" IS {value}")
                    }
                    ["COMMENT", "ON", "COLUMN", target, "IS"] => {
                        let (table, column) = target.split_once('.')?;
                        format!("COMMENT ON COLUMN \"{table}\".\"{column}\" IS {value}")
                    }
                    _ => local_sql(statement)?,
                }
            }
            _ => {
                let sql = local_sql(statement)?;
                if transaction
                    && !matches!(
                        sql.split_ascii_whitespace().next()?,
                        "INSERT" | "DELETE" | "UPDATE"
                    )
                {
                    return None;
                }
                sql
            }
        };
        statements.push(converted);
    }
    (!transaction && count > 1 && statements.len() == count).then_some(statements)
}

/// INT is NUMBER(38,0). LIKE copies the empty shape; the fixture grammar has no defaults.
pub(crate) fn local_sql(sql: &str) -> Option<String> {
    if !SnowflakeEvidence::local_statement(sql) {
        return None;
    }
    let normalized = sql
        .replace('=', " = ")
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_uppercase();
    let words = normalized.split_ascii_whitespace().collect::<Vec<_>>();
    match words.as_slice() {
        ["CREATE", "TABLE", name, "CLONE", source] => {
            Some(format!("CREATE TABLE \"{name}\" CLONE \"{source}\""))
        }
        ["ALTER", "TABLE", name, "SWAP", "WITH", other] => {
            Some(format!("ALTER TABLE \"{name}\" SWAP WITH \"{other}\""))
        }
        ["CREATE", "TABLE", name, "LIKE", source] => Some(format!(
            "CREATE TABLE \"{name}\" AS SELECT * FROM \"{source}\" LIMIT 0"
        )),
        ["CREATE", kind, name, "AS", "SELECT", "*", "FROM", source] => Some(format!(
            "CREATE {kind} \"{name}\" AS SELECT * FROM \"{source}\""
        )),
        ["ALTER", kind, name, "RENAME", "TO", new] => {
            Some(format!("ALTER {kind} \"{name}\" RENAME TO \"{new}\""))
        }
        ["DROP", kind, name] => Some(format!("DROP {kind} \"{name}\"")),
        ["CREATE", "TABLE", ..] if normalized.contains('(') => {
            let (prefix, columns) = normalized.split_once('(')?;
            let table = prefix.strip_prefix("CREATE TABLE ")?.trim_end();
            let mut definitions: Vec<String> = Vec::new();
            for column in columns.strip_suffix(')')?.split(',') {
                let parts = column.split_ascii_whitespace().collect::<Vec<_>>();
                let definition = match parts.as_slice() {
                    [name, "INT"] => format!("\"{name}\" DECIMAL(38,0)"),
                    [name, "INT", "NOT", "NULL"] => format!("\"{name}\" DECIMAL(38,0) NOT NULL"),
                    _ => return None,
                };
                definitions.push(definition);
            }
            Some(format!(
                "CREATE TABLE \"{table}\" ({})",
                definitions.join(", ")
            ))
        }
        ["ALTER", "TABLE", name, "ADD", "COLUMN", column, "INT"] => Some(format!(
            "ALTER TABLE \"{name}\" ADD COLUMN \"{column}\" DECIMAL(38,0)"
        )),
        ["INSERT", "INTO", name, ..] => Some(format!(
            "INSERT INTO \"{name}\" VALUES ({})",
            normalized.split_once('(')?.1.strip_suffix(')')?
        )),
        ["TRUNCATE", "TABLE", name] => Some(format!("TRUNCATE TABLE \"{name}\"")),
        ["DELETE", "FROM", name, "WHERE", key, "=", id] => {
            Some(format!("DELETE FROM \"{name}\" WHERE \"{key}\" = {id}"))
        }
        [
            "UPDATE",
            name,
            "SET",
            column,
            "=",
            value,
            "WHERE",
            key,
            "=",
            id,
        ] => Some(format!(
            "UPDATE \"{name}\" SET \"{column}\" = {value} WHERE \"{key}\" = {id}"
        )),
        _ => Some(normalized),
    }
}

/// The connector's names of the result column types of the one statement `analysis` converted, `None` when it refused or a column is semi-structured, whose VARIANT, OBJECT or ARRAY the type leaves open.
pub(crate) fn snowflake_source_types(analysis: &Analysis) -> Option<Vec<String>> {
    let [converted] = analysis.conversions.as_slice() else {
        return None;
    };
    if !analysis.refusals.is_empty() {
        return None;
    }
    converted
        .columns
        .iter()
        .map(|column| connector_name(column.data_type).map(str::to_owned))
        .collect()
}

/// The name the Snowflake connector reports for `data_type`, `None` for a semi-structured or untyped one.
fn connector_name(data_type: SnowflakeType) -> Option<&'static str> {
    Some(match data_type {
        SnowflakeType::Number { .. } => "FIXED",
        SnowflakeType::Float => "REAL",
        SnowflakeType::Varchar => "TEXT",
        SnowflakeType::Binary => "BINARY",
        SnowflakeType::Boolean => "BOOLEAN",
        SnowflakeType::Date => "DATE",
        SnowflakeType::Time { .. } => "TIME",
        SnowflakeType::TimestampNtz { .. } => "TIMESTAMP_NTZ",
        SnowflakeType::TimestampTz { .. } => "TIMESTAMP_TZ",
        SnowflakeType::TimestampLtz { .. } => "TIMESTAMP_LTZ",
        SnowflakeType::SemiStructured | SnowflakeType::Null => return None,
    })
}
/// DuckDB cannot rename or change the step in place. Only rebuild sequences created
/// in this script: none of the admitted statements can advance or reference them.
pub(crate) fn sequence_statement<'a>(
    sequences: &mut BTreeMap<&'a str, LocalSequence<'a>>,
    sql: &'a str,
    words: &[&'a str],
) -> Option<String> {
    let positive = |value: &str| value.parse::<i64>().ok().filter(|n| *n > 0);
    let (name, sequence, replaced) = match words {
        [
            "CREATE",
            "SEQUENCE",
            name,
            "START",
            "=",
            start,
            "INCREMENT",
            "=",
            step,
            "ORDER",
        ] => (
            *name,
            LocalSequence {
                start: positive(start)?,
                increment: positive(step)?,
                comment: None,
            },
            None,
        ),
        ["ALTER", "SEQUENCE", old, "RENAME", "TO", name] if old != name => {
            (*name, sequences.remove(old)?, Some(*old))
        }
        ["ALTER", "SEQUENCE", name, "SET", "INCREMENT", "=", step]
        | [
            "CREATE",
            "OR",
            "ALTER",
            "SEQUENCE",
            name,
            "INCREMENT",
            "=",
            step,
        ] => {
            let mut sequence = sequences.remove(name)?;
            sequence.increment = positive(step)?;
            (*name, sequence, Some(*name))
        }
        ["ALTER", "SEQUENCE", name, "SET", "COMMENT", "=", ..]
        | ["ALTER", "SEQUENCE", name, "UNSET", "COMMENT"] => {
            let comment = sql.split_once(" = ").map(|(_, text)| text);
            sequences.get_mut(name)?.comment = comment;
            return Some(format!(
                "COMMENT ON SEQUENCE \"{name}\" IS {}",
                comment.unwrap_or("NULL")
            ));
        }
        ["DROP", "SEQUENCE", name] => {
            sequences.remove(name)?;
            return Some(format!("DROP SEQUENCE \"{name}\""));
        }
        _ => return None,
    };
    let mut create = format!(
        "CREATE SEQUENCE \"{name}\" START {} INCREMENT {}",
        sequence.start, sequence.increment
    );
    if let Some(comment) = sequence.comment {
        create.push_str(&format!("; COMMENT ON SEQUENCE \"{name}\" IS {comment}"));
    }
    if sequences.insert(name, sequence).is_some() {
        return None;
    }
    if let Some(old) = replaced {
        return Some(format!(
            "BEGIN TRANSACTION; DROP SEQUENCE \"{old}\"; {create}; COMMIT"
        ));
    }
    Some(create)
}
