//! Named file format declarations in closed scripts. No external file is read.

use std::collections::BTreeMap;

use sqlbabel_evidence::snowflake::profile::main::namespace_read::namespace_read;
use sqlbabel_evidence::snowflake::profile::models::{NamespaceRead, SnowflakeEvidence};

use crate::analysis::_helpers::snowflake::conversion::{
    create_stage, local_name, rows_file, script_identifier, sequence_statement, stage_head,
    stage_name, stage_preflight,
};
use crate::analysis::_helpers::snowflake::stages::{delimited_rows, stage_step, unload_pairs};
use crate::analysis::constants::{STAGE_SCHEMA, TERMINATOR};
use crate::analysis::models::{StageCatalog, StageTable};

pub(crate) fn format_probe(names: &[String]) -> String {
    let selected = names
        .iter()
        .map(|n| format!("'{}'", n.to_ascii_lowercase().replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "SELECT lower(file_format_name) AS name, file_format_type, field_delimiter, skip_header, comment FROM {STAGE_SCHEMA}.file_formats WHERE lower(file_format_name) IN ({selected}) ORDER BY 1"
    )
}

/// CREATE OR ALTER only creates a new format, never discarding an existing format's options.
pub(crate) fn format_script(source: &str, words: &[&str], count: usize) -> Option<Vec<String>> {
    let mut formats: BTreeMap<&str, Option<&str>> = BTreeMap::new();
    let mut files: BTreeMap<String, &str> = BTreeMap::new();
    let raw = source
        .trim()
        .trim_end_matches(';')
        .split(';')
        .map(str::trim);
    if raw.clone().count() != count {
        return None;
    }
    let mut catalog = StageCatalog::default();
    let mut statements: Vec<String> = Vec::new();
    let store = format!("{STAGE_SCHEMA}.file_formats");
    for (step, statement) in words
        .strip_suffix(&[TERMINATOR])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR)
        .zip(raw)
    {
        let sql = match step {
            ["CREATE", "TABLE" | "STAGE", ..] | ["INSERT", "INTO", ..] => {
                let (next, sql, _) = stage_step(statement, catalog)?;
                catalog = next;
                sql
            }
            ["COPY", "INTO", ..] if SnowflakeEvidence::source_statement(statement) => {
                let upper = statement.to_ascii_uppercase();
                let parts = upper.split_ascii_whitespace().collect::<Vec<_>>();
                let change = match parts.as_slice() {
                    [
                        "COPY",
                        "INTO",
                        path,
                        "FROM",
                        table,
                        "FILE_FORMAT",
                        "=",
                        "(TYPE",
                        ..,
                    ] => {
                        let name = rows_file(statement, path)?;
                        let separator = if parts.contains(&"FIELD_DELIMITER") {
                            "'|'"
                        } else {
                            "','"
                        };
                        let (next, unload) = unload_pairs(catalog, &name, table, separator)?;
                        catalog = next;
                        files.insert(name, separator);
                        unload
                    }
                    [
                        "COPY",
                        "INTO",
                        table,
                        "FROM",
                        stage,
                        "FILE_FORMAT",
                        "=",
                        "(FORMAT_NAME",
                        "=",
                        literal,
                    ] => {
                        let name = stage_name(stage.strip_prefix('@')?)?;
                        let format = literal.strip_prefix('\'')?.strip_suffix("')")?;
                        let table = local_name(table)?;
                        if formats.get(format)?.as_ref()? != files.get(&name)?
                            || catalog.tables.insert(table.clone(), StageTable::Loaded)
                                != Some(StageTable::Empty)
                        {
                            return None;
                        }
                        let delimiter = format!(
                            "(SELECT field_delimiter FROM {store} WHERE file_format_name = '{format}')"
                        );
                        format!(
                            "INSERT INTO {table} {}",
                            delimited_rows(&name, false, &delimiter)
                        )
                    }
                    _ => return None,
                };
                format!("BEGIN TRANSACTION; {change}; COMMIT")
            }
            ["CREATE", "FILE", "FORMAT", name, "TYPE", "=", kind]
            | [
                "CREATE",
                "OR",
                "ALTER",
                "FILE",
                "FORMAT",
                name,
                "TYPE",
                "=",
                kind,
            ] => {
                let name = script_identifier(name)?;
                let (defaults, delimiter) = match *kind {
                    "CSV" => ("',', 0", Some("','")),
                    "JSON" => ("NULL, NULL", None),
                    _ => return None,
                };
                if formats.insert(name, delimiter).is_some() {
                    return None;
                }
                format!("INSERT INTO {store} VALUES ('{name}', '{kind}', {defaults}, NULL)")
            }
            [
                "ALTER",
                "FILE",
                "FORMAT",
                name,
                "SET",
                "FIELD_DELIMITER",
                "=",
                delimiter,
            ] if matches!(*delimiter, "'|'" | "','") => {
                *formats.get_mut(name)?.as_mut()? = delimiter;
                format!(
                    "UPDATE {store} SET field_delimiter = {delimiter} WHERE file_format_name = '{name}'"
                )
            }
            ["ALTER", "FILE", "FORMAT", name, "RENAME", "TO", new] => {
                let new = script_identifier(new)?;
                let kind = formats.remove(name)?;
                if *name == new || formats.insert(new, kind).is_some() {
                    return None;
                }
                format!(
                    "UPDATE {store} SET file_format_name = '{new}' WHERE file_format_name = '{name}'"
                )
            }
            ["DROP", "FILE", "FORMAT", name] => {
                formats.remove(name)?;
                format!("DELETE FROM {store} WHERE file_format_name = '{name}'")
            }
            [
                "SELECT",
                "FILE_FORMAT_NAME",
                ",",
                "FILE_FORMAT_TYPE",
                ",",
                "FIELD_DELIMITER",
                ",",
                "SKIP_HEADER",
                ",",
                "COMMENT",
                "FROM",
                "INFORMATION_SCHEMA",
                ".",
                "FILE_FORMATS",
                "WHERE",
                "FILE_FORMAT_SCHEMA",
                "=",
                "CURRENT_SCHEMA",
                "(",
                ")",
                "ORDER",
                "BY",
                "1",
            ] => {
                format!(
                    "SELECT file_format_name AS FILE_FORMAT_NAME, file_format_type AS FILE_FORMAT_TYPE, field_delimiter AS FIELD_DELIMITER, skip_header AS SKIP_HEADER, comment AS COMMENT FROM {store} ORDER BY 1"
                )
            }
            _ => return None,
        };
        if step.windows(2).any(|pair| pair == ["FILE", "FORMAT"]) {
            statements.push(format!("BEGIN TRANSACTION; {sql}; COMMIT"));
        } else {
            statements.push(sql);
        }
    }
    let first = statements.first_mut()?;
    *first = format!(
        "{}; CREATE TABLE {store} (file_format_name VARCHAR PRIMARY KEY, file_format_type VARCHAR, field_delimiter VARCHAR, skip_header DECIMAL(38,0), comment VARCHAR); {first}",
        stage_preflight(&catalog)
    );
    (statements.len() == count).then_some(statements)
}

pub(crate) fn object_read(sql: &str, count: usize) -> Option<(Vec<String>, Vec<String>)> {
    if let Some(read) = live_metadata(sql, count) {
        return Some((read, vec!["Run in a fresh database. DuckDB reports its own catalogue. It does not enforce informational keys or install clustering, scheduling, retention or access policies.".to_owned()]));
    }
    if let Some(read) = declaration_read(sql, count) {
        return Some((vec![read], vec!["Only the final query result is returned. DuckDB creates no objects, changes no session settings, accesses no files and enforces no security policy.".to_owned()]));
    }
    let statements = local_object_read(sql)?;
    (statements.len() == count).then(|| (statements, vec!["Use a fresh database. The metadata describes only the object created by this script.".to_owned()]))
}

fn live_metadata(sql: &str, count: usize) -> Option<Vec<String>> {
    let mut steps = sql
        .trim()
        .trim_end_matches(';')
        .split(';')
        .map(str::trim)
        .collect::<Vec<_>>();
    if steps.len() != count {
        return None;
    }
    let query = steps.pop()?;
    query.strip_prefix("SHOW ")?;
    let first = *steps.first()?;
    let mut statements: Vec<String> = Vec::new();
    if let Some(namespace) = namespace_read(&steps, query) {
        let db = first.split_ascii_whitespace().nth(3)?;
        let db = if matches!(db, "{{run_database}}") {
            "RUN_DATABASE"
        } else {
            script_identifier(db)?
        };
        statements.push(format!("ATTACH ':memory:' AS \"{db}\""));
        let schema = steps
            .get(1)
            .and_then(|step| step.strip_prefix("CREATE TRANSIENT SCHEMA "));
        let source = if let Some(schema) = schema {
            let name =
                script_identifier(schema.split_ascii_whitespace().next()?.split_once('.')?.1)?;
            statements.push(format!("CREATE SCHEMA \"{db}\".\"{name}\""));
            format!("duckdb_schemas() WHERE database_name = '{db}' AND schema_name = '{name}'")
        } else {
            format!("duckdb_databases() WHERE database_name = '{db}'")
        };
        let read = match namespace {
            NamespaceRead::Database(_) => format!(
                r#"SELECT '' AS "options", NULL::VARCHAR AS "retention_time", coalesce(comment, '') AS "comment" FROM {source}"#
            ),
            NamespaceRead::Schema { .. } => {
                format!(
                    r#"SELECT schema_name AS "name", '' AS "options", coalesce(comment, '') AS "comment" FROM {source}"#
                )
            }
            NamespaceRead::Extension(_) => {
                format!(
                    r#"SELECT 'MAX_DATA_EXTENSION_TIME_IN_DAYS' AS "key", NULL::VARCHAR AS "override" FROM {source}"#
                )
            }
            _ => return None,
        };
        statements.push(read);
        return Some(statements);
    }
    let base = first
        .strip_prefix("CREATE TRANSIENT TABLE ")?
        .split_ascii_whitespace()
        .next()?;
    let base = script_identifier(base)?;
    statements.push(format!("CREATE TABLE \"{base}\" (ID DECIMAL(38,0))"));
    let local = "database_name = current_database() AND schema_name = current_schema()";
    let read = if SnowflakeEvidence::index_probe(&steps, query) {
        format!(
            "SELECT count(*)::DECIMAL(18,0) AS N FROM duckdb_indexes() WHERE {local} AND table_name = '{base}'"
        )
    } else if SnowflakeEvidence::schedule_probe(&steps, query) {
        let source = if let Some(view) = steps.get(1)?.strip_prefix("CREATE VIEW ") {
            let name = view.split_ascii_whitespace().next()?;
            statements.push(format!(
                "CREATE VIEW \"{name}\" AS SELECT ID FROM \"{base}\""
            ));
            format!("duckdb_views() WHERE {local} AND view_name = '{name}'")
        } else {
            format!("duckdb_tables() WHERE {local} AND table_name = '{base}'")
        };
        format!(r#"SELECT 'DATA_METRIC_SCHEDULE' AS "key", FALSE AS HAS_OVERRIDE FROM {source}"#)
    } else {
        let (name, _) = SnowflakeEvidence::cluster_read(&steps, query)?;
        if name != base {
            statements.push(format!(
                "CREATE TABLE \"{name}\" AS SELECT ID FROM \"{base}\""
            ));
        }
        format!(
            "SELECT table_name AS TABLE_NAME, '' AS KEY_COLUMNS FROM duckdb_tables() WHERE {local} AND table_name = '{name}'"
        )
    };
    statements.push(read);
    Some(statements)
}

fn local_object_read(sql: &str) -> Option<Vec<String>> {
    let (setup, query) = sql.trim().trim_end_matches(';').rsplit_once(';')?;
    let (create, change) = setup
        .split_once(';')
        .map_or((setup, None), |(first, second)| {
            (first, Some(second.trim()))
        });
    let (create, query) = (create.trim(), query.trim());
    let (kind, name) = SnowflakeEvidence::object_metadata(create, query)?;
    let describe = query.starts_with("DESC ");
    let words = create.split_ascii_whitespace().collect::<Vec<_>>();
    let (setup, read) = match kind {
        "SEQUENCE" => {
            let (_, setup) = sequence_statement(Default::default(), create, &words)?;
            let read = format!(
                r#"SELECT sequence_name AS "name", coalesce(last_value + increment_by, start_value)::DECIMAL(38,0) AS "next_value", increment_by::DECIMAL(38,0) AS "interval", 'Y' AS "ordered" FROM duckdb_sequences() WHERE database_name = current_database() AND schema_name = current_schema() AND sequence_name = '{name}'"#
            );
            (setup, read)
        }
        "FILE FORMAT" => {
            let setup = format_script(create, &words, 1)?.pop()?;
            let source = format!("{STAGE_SCHEMA}.file_formats WHERE file_format_name = '{name}'");
            let read = if describe {
                format!(
                    r#"SELECT 'FIELD_DELIMITER' AS "property", field_delimiter AS "property_value" FROM {source} UNION ALL SELECT 'TYPE', file_format_type FROM {source} ORDER BY 1"#
                )
            } else {
                format!(
                    r#"SELECT file_format_name AS "name", file_format_type AS "type" FROM {source}"#
                )
            };
            (setup, read)
        }
        "STAGE" => {
            let store = stage_name(name)?;
            let (_, comment) = stage_head(create)?;
            let setup = format!(
                "{}; {}",
                stage_preflight(&Default::default()),
                create_stage(&store, false, comment)
            );
            let read = if describe {
                r#"SELECT * FROM (VALUES ('FIELD_DELIMITER', ','), ('TYPE', 'CSV')) AS defaults("property", "property_value") ORDER BY 1"#.to_owned()
            } else {
                format!(
                    r#"SELECT upper(substr(table_name, 7)) AS "name", 'INTERNAL' AS "type", coalesce(comment, '') AS "comment" FROM duckdb_tables() WHERE database_name = current_database() AND schema_name = '{STAGE_SCHEMA}' AND table_name = '{store}'"#
                )
            };
            (setup, read)
        }
        _ => return None,
    };
    let mut output = vec![setup];
    if let Some(change) = change {
        let (head, value) = stage_head(change)?;
        if !matches!(kind, "STAGE") || head != format!("ALTER STAGE {name} SET COMMENT = ") {
            return None;
        }
        output.push(format!(
            "COMMENT ON TABLE {STAGE_SCHEMA}.{} IS '{}'",
            stage_name(name)?,
            value?
        ));
    }
    output.push(read);
    Some(output)
}
/// Split from the right to keep semicolons inside the first statement’s Java body.
fn declaration_read(sql: &str, count: usize) -> Option<String> {
    let mut steps = sql
        .trim()
        .trim_end_matches(';')
        .rsplitn(count, ';')
        .map(str::trim)
        .collect::<Vec<_>>();
    steps.reverse();
    let query = steps.pop()?;
    if let Some((value, alias)) = SnowflakeEvidence::staged_select(&steps, query) {
        let precision = value.unsigned_abs().to_string().len();
        return Some(format!(
            "SELECT ({value})::DECIMAL({precision},0) AS \"{alias}\""
        ));
    }
    if let Some((left, right)) = SnowflakeEvidence::inferred_pair(&steps, query) {
        return Some(format!(
            "SELECT * FROM (VALUES ('c1', 'NUMBER({left}, 0)', TRUE, 0::DECIMAL(4,0)), ('c2', 'NUMBER({right}, 0)', TRUE, 1::DECIMAL(4,0))) AS inferred(COLUMN_NAME, TYPE, NULLABLE, ORDER_ID) ORDER BY ORDER_ID"
        ));
    }
    if let Some((name, policy, bound)) = SnowflakeEvidence::lifecycle_read(&steps, query) {
        let rows = usize::from(bound);
        return Some(format!(
            "SELECT COUNT(*)::DECIMAL(18,0) AS N, MAX('{name}') AS OBJECT_NAME, MAX('{policy}') AS RULE_NAME FROM range({rows})"
        ));
    }
    Some(match namespace_read(&steps, query)? {
        NamespaceRead::FeaturePolicy(Some(name)) => {
            format!("SELECT 1::DECIMAL(18,0) AS N, '{name}' AS RULE_NAME")
        }
        NamespaceRead::FeaturePolicy(None) => {
            "SELECT 0::DECIMAL(18,0) AS N, NULL::VARCHAR AS RULE_NAME".to_owned()
        }
        NamespaceRead::Schemas(name) => format!(
            r#"SELECT * FROM (VALUES ('{name}', 'SCHEMA'), ('PUBLIC', 'SCHEMA')) AS schemas("name", "kind") ORDER BY 1"#
        ),
        NamespaceRead::Table(name) => format!(r#"SELECT '{name}' AS "name", 'TABLE' AS "kind""#),
        NamespaceRead::Extension(_) | NamespaceRead::Schema { .. } | NamespaceRead::Database(_) => {
            return None;
        }
    })
}
