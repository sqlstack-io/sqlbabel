//! Snowflake result types and isolated replay of Snowflake's local integer table and view fixtures.

use crate::analysis::constants::TERMINATOR;
use crate::analysis::constants::{
    ARGUMENT_SEPARATOR, MAX_SCRIPT_COMMENT, MAX_SCRIPT_DIGITS, MAX_STAGE_PARTS, NUMBER_SIGNATURE,
    SNOWFLAKE_FUNCTIONS, SQL_NULL, TEXT_SIGNATURE,
};
use crate::analysis::types::{MetricTable, MetricTables};
use sqlbabel_convert::snowflake::analysis::models::Analysis;
use sqlbabel_convert::snowflake::catalogue::constants::RULES;
use sqlbabel_evidence::cases::models::{CatalogueKind, LoadedCase};
use sqlbabel_evidence::constants::NO_EFFECT_RULE;
use sqlbabel_evidence::dialects::types::EvidenceProfile;
use sqlbabel_evidence::snowflake::profile::models::SnowflakeEvidence;
use sqlbabel_evidence::verify::models::EffectConversion;
use sqlbabel_semantics::duckdb::profile::main::duckdb_builtin_function::duckdb_builtin_function;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_syntax::tokens::models::TokenType;
use sqlbabel_syntax::{Dialect, Expression};
use sqlbabel_syntax_snowflake::tokenize;
use sqlbabel_syntax_snowflake::{dialect_tokens, parse_expressions};
use sqlbabel_tokenize::TokenKind;

use crate::analysis::constants::{
    INTEGER_DIGITS, MAX_STAGE_NAME, STAGE_FIELDS, STAGE_SCHEMA, STATEMENT_REFUSAL, VIEW,
};
use crate::analysis::main::local_script::local_script;
use crate::analysis::main::stage_script::stage_script;
use crate::analysis::models::{LocalRelation, LocalSequence, StageCatalog, StageFile, StageTable};
use std::collections::{BTreeMap, BTreeSet};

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
            let mut columns: Vec<&str> = Vec::new();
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
    if let Some(mut setup) = stage_script(&source.join(";\n"), source.len()) {
        let probes = effect
            .state
            .iter()
            .map(|probe| match (probe.catalogue, probe.table.as_deref()) {
                (Some(CatalogueKind::Stages), None) => {
                    Some(super::objects::stage_probe(&probe.names))
                }
                (Some(CatalogueKind::StageRows), Some(name)) => Some(format!(
                    "{} ORDER BY 1, 2",
                    stage_rows(&stage_name(name)?, false)
                )),
                (None, Some(name)) => {
                    Some(format!("SELECT * FROM {} ORDER BY 1", local_name(name)?))
                }
                _ => None,
            })
            .collect::<Option<Vec<_>>>();
        let Some(probes) = probes else {
            return refused();
        };
        let statements = setup.split_off(case.setup.len());
        return EffectConversion::Converted {
            setup,
            statements,
            probes,
            provenance: Box::default(),
        };
    }
    let converted = if effect.state.iter().any(|probe| {
        matches!(
            probe.catalogue,
            Some(CatalogueKind::Constraints | CatalogueKind::FileFormats)
        )
    }) {
        crate::analysis::main::managed_script::managed_script(
            &source.join(";\n"),
            source.len(),
            false,
        )
        .map(|(sql, _)| sql)
    } else if effect
        .state
        .iter()
        .any(|probe| probe.table.is_some() || probe.catalogue == Some(CatalogueKind::Sequences))
    {
        let script = source.join(";\n");
        local_script(&script, source.len()).or_else(|| {
            crate::analysis::main::routine_script::routine_script(&script, source.len(), false)
        })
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
                let mut names: Vec<String> = Vec::new();
                for name in &probe.names {
                    names.push(format!("'{}'", name.replace('\'', "''")));
                }
                let names = names.join(", ");
                Ok(format!(
                    "SELECT LOWER(sequence_name) AS name, start_value::VARCHAR AS start_value, increment_by::VARCHAR AS increment, \
                     CASE WHEN last_value IS NULL THEN start_value ELSE last_value + increment_by END::VARCHAR AS next_value, 'YES' AS ordered, comment \
                     FROM duckdb_sequences() WHERE database_name = current_database() AND schema_name = current_schema() AND LOWER(sequence_name) IN ({names}) ORDER BY 1"
                ))
            }
            (Some(CatalogueKind::Constraints), Some(table)) => {
                Ok(super::constraints::constraint_probe(table, &probe.names))
            }
            (Some(CatalogueKind::FileFormats), None) => {
                Ok(super::formats::format_probe(&probe.names))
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
fn swap_tables<'a>(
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
                        let Ok(value) = value.strip_suffix(')')?.parse::<i64>() else {
                            return None;
                        };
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
                        if matches!(value.as_str(), "NULL") {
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
        SnowflakeType::SpatialDimension
        | SnowflakeType::SpatialPointCount
        | SnowflakeType::Number { .. } => "FIXED",
        SnowflakeType::Float => "REAL",
        SnowflakeType::Vector { .. } => "VECTOR",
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

/// A replacement shape must preserve all existing columns in order.
fn appended_column<'a>(object: &LocalRelation<'a>, shape: LocalRelation<'a>) -> Option<&'a str> {
    let (new, previous) = shape.columns.split_last()?;
    (previous == object.columns
        && !object.columns.contains(new)
        && !object.not_null
        && object.default_column.is_none()
        && object.view_source.is_none())
    .then_some(*new)
}

fn signed_integer(text: &str) -> Option<i128> {
    let Ok(value) = text.parse() else {
        return None;
    };
    Some(value)
}

/// Rebuild only ordered sequences created here, which no admitted expression can advance.
pub(crate) fn sequence_statement<'a>(
    mut sequences: BTreeMap<&'a str, LocalSequence<'a>>,
    sql: &'a str,
    words: &[&'a str],
) -> Option<(BTreeMap<&'a str, LocalSequence<'a>>, String)> {
    let positive = |value: &str| {
        let Ok(n) = value.parse::<i64>() else {
            return None;
        };
        (n > 0).then_some(n)
    };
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
            return Some((
                sequences,
                format!(
                    "COMMENT ON SEQUENCE \"{name}\" IS {}",
                    comment.unwrap_or("NULL")
                ),
            ));
        }
        ["DROP", "SEQUENCE", name] => {
            sequences.remove(name)?;
            return Some((sequences, format!("DROP SEQUENCE \"{name}\"")));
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
        return Some((
            sequences,
            format!("BEGIN TRANSACTION; DROP SEQUENCE \"{old}\"; {create}; COMMIT"),
        ));
    }
    Some((sequences, create))
}

/// Prove uniqueness from the literal first column, before any other kind of write.
fn unique_source(prior: &[String], source: &str, key: &str) -> Option<()> {
    let mut keys: BTreeSet<i128> = BTreeSet::new();
    let mut declared = false;
    for statement in prior {
        if let Some(columns) = statement.strip_prefix(&format!("CREATE TABLE {source} (")) {
            declared = columns.split_once(' ')?.0 == key;
        } else if let Some(row) = statement.strip_prefix(&format!("INSERT INTO {source} VALUES ("))
        {
            let key = signed_integer(row.split_once(',')?.0.trim())?;
            if !keys.insert(key) {
                return None;
            }
        } else if statement.starts_with(&format!("INSERT INTO {source} "))
            || (!statement.starts_with("CREATE TABLE ") && !statement.starts_with("INSERT INTO "))
        {
            return None;
        }
    }
    declared.then_some(())
}

/// Only newly created destinations let us measure the rows written by both branches, including duplicates.
pub(crate) fn routed_write(
    sql: &str,
    objects: &BTreeMap<&str, LocalRelation<'_>>,
    prior: &[String],
) -> Option<String> {
    let table = |name: &str| {
        let quoted = format!("\"{name}\"");
        let relation = objects.get(quoted.as_str())?;
        (relation.view_source.is_none() && matches!(relation.columns.as_slice(), [_, _]))
            .then_some(quoted)
    };
    if let Some(merge) = sql.strip_prefix("MERGE INTO ") {
        let (target, rest) = merge.split_once(" USING ")?;
        let (source, _) = rest.split_once(" ON ")?;
        let (key, value) = merge
            .split_once(" INSERT (")?
            .1
            .split_once(") VALUES ")?
            .0
            .split_once(", ")?;
        let render = |target: &str, source: &str, key: &str, value: &str| {
            format!(
                "MERGE INTO {target} USING {source} ON {target}.{key} = {source}.{key} WHEN MATCHED THEN UPDATE SET {value} = {source}.{value} WHEN NOT MATCHED THEN INSERT ({key}, {value}) VALUES ({source}.{key}, {source}.{value})"
            )
        };
        if target == source || key == value || sql != render(target, source, key, value) {
            return None;
        }
        let (source, target) = (table(source)?, table(target)?);
        let (key, value) = (format!("\"{key}\""), format!("\"{value}\""));
        for name in [&source, &target] {
            let columns = &objects.get(name.as_str())?.columns;
            if !columns.contains(&key.as_str()) || !columns.contains(&value.as_str()) {
                return None;
            }
        }
        unique_source(prior, &source, &key)?;
        return Some(render(&target, &source, &key, &value));
    }
    let (branches, selection) = sql.split_once(" SELECT ")?;
    let (projection, source) = selection.split_once(" FROM ")?;
    let source = table(source)?;
    let (x, y) = projection.split_once(", ")?;
    let column = |name: &str| {
        let quoted = format!("\"{name}\"");
        objects
            .get(source.as_str())?
            .columns
            .contains(&quoted.as_str())
            .then_some(quoted)
    };
    column(x)?;
    column(y)?;
    if x == y {
        return None;
    }
    let [.., left, right] = prior else {
        return None;
    };
    let created = |sql: &String| {
        sql.strip_prefix("CREATE TABLE ")?
            .split_once(" (")
            .map(|(name, _)| name.to_owned())
    };
    let (left, right) = (created(left)?, created(right)?);
    let mut targets = [left.as_str(), right.as_str()]
        .into_iter()
        .collect::<BTreeSet<_>>();
    let mut insert = |branch: &str| {
        let (name, pair) = branch.split_once(" VALUES (")?;
        let name = table(name)?;
        let (a, b) = pair.strip_suffix(')')?.split_once(", ")?;
        (name != source && targets.remove(name.as_str())).then_some(format!(
            "INSERT INTO {name} SELECT {}, {} FROM {source}",
            column(a)?,
            column(b)?
        ))
    };
    let (first, second) = if let Some(all) = branches.strip_prefix("INSERT ALL INTO ") {
        let (a, b) = all.split_once(" INTO ")?;
        (insert(a)?, insert(b)?)
    } else {
        let (a, b) = branches
            .strip_prefix("INSERT FIRST WHEN ")?
            .split_once(" WHEN ")?;
        let (left, a) = a.split_once(" THEN INTO ")?;
        let (right, b) = b.split_once(" THEN INTO ")?;
        let (key, eq) = left.split_once(" = ")?;
        let (other, gt) = right.split_once(" > ")?;
        let first = format!("{} = {}", column(key)?, signed_integer(eq)?);
        let second = format!("{} > {}", column(other)?, signed_integer(gt)?);
        (
            format!("{} WHERE {first}", insert(a)?),
            format!("{} WHERE ({first}) IS NOT TRUE AND {second}", insert(b)?),
        )
    };
    Some(format!(
        "BEGIN TRANSACTION; {first}; {second}; COMMIT; SELECT (SELECT count(*) FROM {left}) + (SELECT count(*) FROM {right}) AS \"Count\""
    ))
}

/// Apply a schema change only while no local view depends on the old shape.
pub(crate) fn alter_relation<'a>(
    mut objects: BTreeMap<&'a str, LocalRelation<'a>>,
    sql: &'a str,
    words: &[&'a str],
) -> Option<(BTreeMap<&'a str, LocalRelation<'a>>, String)> {
    let referenced = |name: &str| objects.values().any(|item| item.view_source == Some(name));
    match words {
        ["CREATE", "OR", "ALTER", "TABLE", name, ..] => {
            let shape = local_relation(sql, words, &objects)?;
            if referenced(name) {
                return None;
            }
            let object = objects.get_mut(name)?;
            let new = appended_column(object, shape)?;
            object.columns.push(new);
            return Some((
                objects,
                format!("ALTER TABLE {name} ADD COLUMN {new} DECIMAL(38,0)"),
            ));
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
        ] if !referenced(name) && objects.get(name)?.default_column == Some(*column) => {
            objects.get_mut(name)?.default_column = None;
        }
        ["ALTER", "TABLE", name, "SWAP", "WITH", other] => {
            if referenced(name) || referenced(other) {
                return None;
            }
            return swap_tables(objects, name, other);
        }
        ["ALTER", kind, name, "RENAME", "TO", _] | ["DROP", kind, name] => {
            if referenced(name) {
                return None;
            }
            let object = objects.remove(name)?;
            if (*kind == VIEW) != object.view_source.is_some() {
                return None;
            }
            if let ["ALTER", _, _, "RENAME", "TO", new] = words
                && objects.insert(new, object).is_some()
            {
                return None;
            }
        }
        ["ALTER", "TABLE", name, "ADD", "COLUMN", column, _]
            if !referenced(name)
                && objects.get(name)?.view_source.is_none()
                && !objects.get(name)?.columns.contains(column) =>
        {
            objects.get_mut(name)?.columns.push(column);
        }
        _ => return None,
    }
    Some((objects, sql.to_owned()))
}

/// Only unquoted names and numeric data are eligible, so case folding cannot alter literals.
pub(crate) fn namespace_source(sql: &str) -> Option<String> {
    let sql = sql.trim();
    let sql = sql.strip_suffix(';').unwrap_or(sql);
    if !sql.get(..6)?.eq_ignore_ascii_case("create")
        || !sql.contains(';')
        || sql.matches(';').count() >= crate::analysis::constants::NAMESPACE_STATEMENT_LIMIT
    {
        return None;
    }
    Some(sql.to_ascii_uppercase())
}

/// Ignore only whitespace. Strings, quoted names and comments must never become commands.
pub(crate) fn namespace_words(sql: &str) -> Option<Vec<&str>> {
    let Ok(tokens) = sqlbabel_syntax_snowflake::tokenize(sql, sqlbabel_syntax::Dialect::Snowflake)
    else {
        return None;
    };
    let words = tokens
        .iter()
        .filter(|token| token.kind != sqlbabel_tokenize::TokenKind::Whitespace)
        .map(|token| token.text(sql))
        .collect::<Vec<_>>();
    (matches!(words.as_slice(), ["CREATE", "TRANSIENT", "DATABASE", ..]) && words.contains(&";"))
        .then_some(words)
}

/// Move only to a fresh name, or exchange two distinct, known objects.
pub(crate) fn exchange<'a, T>(
    mut objects: BTreeMap<&'a str, T>,
    (old, new): (&'a str, &'a str),
    (action, prep): (&str, &str),
) -> Option<(BTreeMap<&'a str, T>, bool)> {
    let value = objects.remove(old)?;
    match (action, prep, objects.insert(new, value)) {
        ("RENAME", "TO", None) if old != new => Some((objects, false)),
        ("SWAP", "WITH", Some(other)) => {
            objects.insert(old, other);
            Some((objects, true))
        }
        _ => None,
    }
}

/// Quoting a literal or a bare context function would turn it into a column lookup.
pub(crate) fn namespace_name(s: &str) -> Option<String> {
    if s.len() > crate::analysis::constants::IDENTIFIER_LIMIT
        || !s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        || !s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        || s.starts_with("CURRENT_")
        || matches!(
            s,
            "SYSTEM"
                | "SYSDATE"
                | "LOCALTIME"
                | "LOCALTIMESTAMP"
                | "USER"
                | "SESSION_USER"
                | "SYSTEM_USER"
                | "TEMP"
                | "MEMORY"
                | "MAIN"
                | "INFORMATION_SCHEMA"
                | "PG_CATALOG"
                | "SQLBABEL_SWAP"
        )
    {
        return None;
    }
    let Ok(tokens) = dialect_tokens(s, Dialect::Snowflake) else {
        return None;
    };
    if !matches!(tokens.as_slice(), [token] if matches!(token.token_type, TokenType::Var | TokenType::Identifier))
    {
        return None;
    }
    let Ok(expressions) = parse_expressions(tokens, Dialect::Snowflake) else {
        return None;
    };
    matches!(expressions.as_slice(), [Expression::Column(_)]).then(|| format!("\"{s}\""))
}

pub(crate) fn create_or_drop_namespace<'a>(
    mut databases: crate::analysis::types::LocalDatabases<'a>,
    mut output: Vec<String>,
    statement: &[&'a str],
) -> Option<(crate::analysis::types::LocalDatabases<'a>, Vec<String>)> {
    match statement {
        ["CREATE", "TRANSIENT", "DATABASE", db, options @ ..] => {
            let options = options
                .strip_suffix(&["DATA_RETENTION_TIME_IN_DAYS", "=", "0"])
                .unwrap_or(options);
            let target = namespace_name(db)?;
            output.push(format!("ATTACH ':memory:' AS {target}"));
            let schemas = match options {
                [] => {
                    output.push(format!("CREATE SCHEMA {target}.\"PUBLIC\""));
                    BTreeMap::from([("PUBLIC", BTreeMap::new())])
                }
                ["CLONE", source] => {
                    output.push(format!(
                        "COPY FROM DATABASE {} TO {target}",
                        namespace_name(source)?
                    ));
                    databases.get(source).cloned()?
                }
                _ => return None,
            };
            if databases.insert(*db, schemas).is_some() {
                return None;
            }
        }
        [
            "CREATE",
            "TRANSIENT",
            "SCHEMA",
            db,
            ".",
            schema,
            options @ ..,
        ] => {
            let schemas = databases.get_mut(db)?;
            let target = format!("{}.{}", namespace_name(db)?, namespace_name(schema)?);
            output.push(format!("CREATE SCHEMA {target}"));
            let tables = match options {
                [] | ["DATA_RETENTION_TIME_IN_DAYS", "=", "0"] => BTreeMap::new(),
                ["CLONE", source_db, ".", source] if source_db == db => {
                    let tables = schemas.get(source)?;
                    for table in tables.keys() {
                        output.push(format!("CREATE TABLE {target}.{table} AS SELECT * FROM \"{db}\".\"{source}\".{table}"));
                    }
                    tables.clone()
                }
                _ => return None,
            };
            if schemas.insert(*schema, tables).is_some() {
                return None;
            }
        }
        ["DROP", "SCHEMA", db, ".", schema] => {
            databases.get_mut(db)?.remove(schema)?;
            output.push(format!("DROP SCHEMA \"{db}\".\"{schema}\" CASCADE"));
        }
        ["DROP", "DATABASE", db] => {
            databases.remove(db)?;
            output.push(format!("DETACH \"{db}\""));
        }
        _ => return None,
    }
    Some((databases, output))
}

/// Keep the same literal in both dialects without interpreting escapes.
pub(crate) fn script_comment(text: &str) -> bool {
    text.len() <= MAX_SCRIPT_COMMENT
        && text
            .strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
            .is_some_and(|s| s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b' '))
}

pub(crate) fn script_identifier(text: &str) -> Option<&str> {
    namespace_name(text)?;
    Some(text)
}

/// Quoting does not prevent DuckDB from treating a call like TRY(x) as a special form.
pub(crate) fn routine_name<'a>(text: &'a str, signature: &str) -> Option<&'a str> {
    let name = script_identifier(text)?;
    if !signature.is_empty() {
        let function = format!("fn:{name}");
        if duckdb_builtin_function(name)
            || SNOWFLAKE_FUNCTIONS.lines().any(|builtin| builtin == name)
            || RULES
                .iter()
                .any(|rule| rule.constructs.contains(&function.as_str()))
        {
            return None;
        }
    }
    Some(name)
}

pub(crate) fn script_integer(text: &str) -> Option<&str> {
    (text.bytes().all(|b| b.is_ascii_digit())
        && !text.is_empty()
        && text.len() <= MAX_SCRIPT_DIGITS)
        .then_some(text)
}

fn addition<'a>(body: &'a str, arg: &str, table: bool) -> Option<&'a str> {
    let sql = body.strip_prefix('\'')?.strip_suffix('\'')?;
    let words = sql.split_ascii_whitespace().collect::<Vec<_>>();
    let arg = script_identifier(arg)?;
    match words.as_slice() {
        [x, "+", n] if !table && x.eq_ignore_ascii_case(arg) => script_integer(n),
        [select, x, union, all, second, y, "+", n]
            if table
                && x.eq_ignore_ascii_case(arg)
                && y.eq_ignore_ascii_case(arg)
                && select.eq_ignore_ascii_case("SELECT")
                && second.eq_ignore_ascii_case("SELECT")
                && union.eq_ignore_ascii_case("UNION")
                && all.eq_ignore_ascii_case("ALL") =>
        {
            script_integer(n)
        }
        _ => None,
    }
}

pub(crate) fn routine_calls(args: &[&str], name: &str, signature: &str) -> Option<String> {
    let mut expressions: Vec<String> = Vec::new();
    for call in args.split(|word| *word == ARGUMENT_SEPARATOR) {
        let [id, "(", value, ")"] = call else {
            return None;
        };
        if *id != name
            || !(*value == SQL_NULL && signature == NUMBER_SIGNATURE
                || script_integer(value).is_some())
        {
            return None;
        }
        expressions.push(format!("\"{name}\"({value})"));
    }
    Some(format!("SELECT {}", expressions.join(", ")))
}
/// Match complete token sequences, keeping string bodies, comments and VALUE keys case sensitive.
pub(crate) fn script_words(sql: &str) -> Option<Vec<String>> {
    if !sql.trim_start().get(..6)?.eq_ignore_ascii_case("CREATE") {
        return None;
    }
    projection_words(sql)
}

pub(crate) fn projection_words(sql: &str) -> Option<Vec<String>> {
    let Ok(tokens) = tokenize(sql, Dialect::Snowflake) else {
        return None;
    };
    let mut words: Vec<String> = Vec::new();
    for token in tokens
        .iter()
        .filter(|t| matches!(t.kind, TokenKind::Significant(_)))
    {
        let text = token.text(sql);
        let key =
            matches!(words.as_slice(), [.., value, colon] if value == "VALUE" && colon == ":");
        words.push(
            if text.starts_with(['\'', '"']) || text.starts_with("$$") || key {
                text.to_owned()
            } else {
                text.to_ascii_uppercase()
            },
        );
    }
    Some(words)
}

pub(crate) fn routine_definition<'a>(
    first: &[&'a str],
) -> Option<(&'static str, String, Option<&'a str>)> {
    Some(match first {
        [
            "CREATE",
            "TYPE",
            _,
            "AS",
            "NUMBER",
            "(",
            precision,
            ",",
            "0",
            ")",
        ] => {
            let Ok(width) = script_integer(precision)?.parse::<u8>() else {
                return None;
            };
            if !(1..=38).contains(&width) {
                return None;
            }
            ("", format!(" AS DECIMAL({width},0)"), None)
        }
        [
            "CREATE",
            "FUNCTION",
            _,
            "(",
            arg,
            "NUMBER",
            ")",
            "RETURNS",
            "NUMBER",
            "LANGUAGE",
            "SQL",
            "AS",
            body,
        ] => {
            let offset = addition(body, arg, false)?;
            (
                "NUMBER",
                format!("(x DECIMAL(38,0)) AS (x + {offset})::DECIMAL(38,0)"),
                None,
            )
        }
        [
            "CREATE",
            "FUNCTION",
            _,
            "(",
            arg,
            "NUMBER",
            ")",
            "RETURNS",
            "TABLE",
            "(",
            col,
            "NUMBER",
            ")",
            "LANGUAGE",
            "SQL",
            "AS",
            body,
        ] => {
            let col = script_identifier(col)?;
            let offset = addition(body, arg, true)?;
            (
                "NUMBER",
                format!(
                    "(x DECIMAL(38,0)) AS TABLE SELECT x AS \"{col}\" UNION ALL SELECT x + {offset}"
                ),
                Some(col),
            )
        }
        [
            "CREATE",
            "FUNCTION",
            _,
            "(",
            arg,
            "DOUBLE",
            ")",
            "RETURNS",
            "DOUBLE",
            "LANGUAGE",
            "JAVASCRIPT",
            "AS",
            body,
        ] => {
            let expr = body.strip_prefix("'return ")?.strip_suffix(";'")?;
            let factor = script_integer(
                expr.strip_prefix(script_identifier(arg)?)?
                    .strip_prefix(" * ")?,
            )?;
            if factor.starts_with('0') {
                return None;
            }
            ("DOUBLE", format!("(x DOUBLE) AS x * {factor}"), None)
        }
        _ => return None,
    })
}

pub(crate) fn custom_metric(
    def: &[&str],
    args: &[&str],
    scope: &[&str],
    tables: &MetricTables<'_>,
) -> Option<String> {
    let [
        signature @ ..,
        "RETURNS",
        "NUMBER",
        "COMMENT",
        "=",
        comment,
        "AS",
        body,
    ] = def
    else {
        return None;
    };
    if !script_comment(comment) {
        return None;
    }
    let body = body.to_ascii_uppercase();
    if signature == ["(", "T", "TABLE", "(", "X", "NUMBER", ")", ")"] {
        let t = metric_projection(args, scope, tables, (NUMBER_SIGNATURE, false))?;
        return Some(match body.as_str() {
            "'SELECT COUNT(*) FROM T WHERE X <= 0'" => {
                format!("SELECT count(*) FROM {t} t(x) WHERE x <= 0")
            }
            "'SELECT 100 * COUNT_IF(X <= 0) / COUNT(*) FROM T'" => format!(
                "SELECT CAST(100 * count_if(x <= 0) / count(*) AS DECIMAL(38,6)) FROM {t} t(x)"
            ),
            _ => return None,
        });
    }
    let pair = match signature {
        [
            "(",
            "T",
            "TABLE",
            "(",
            "X",
            "NUMBER",
            ")",
            ",",
            "U",
            "TABLE",
            "(",
            "Y",
            "NUMBER",
            ")",
            ")",
        ] => false,
        [
            "(",
            "T",
            "TABLE",
            "(",
            "X",
            "NUMBER",
            ",",
            "A",
            "NUMBER",
            ")",
            ",",
            "U",
            "TABLE",
            "(",
            "Y",
            "NUMBER",
            ",",
            "B",
            "NUMBER",
            ")",
            ")",
        ] => true,
        _ => return None,
    };
    let split = args.iter().position(|w| matches!(*w, ")"))?;
    let left = args.get(1..split)?;
    args.strip_prefix(&["("])?;
    let right = args
        .get(split..)?
        .strip_prefix(&[")", ",", "("])?
        .strip_suffix(&[")"])?;
    let t = metric_projection(left, scope, tables, (NUMBER_SIGNATURE, pair))?;
    let u = metric_projection(right, scope, tables, (NUMBER_SIGNATURE, pair))?;
    Some(match (pair, body.as_str()) {
        (false, "'SELECT COUNT(*) FROM T WHERE X NOT IN (SELECT Y FROM U)'") => {
            format!("SELECT count(*) FROM {t} t(x) WHERE x NOT IN {u}")
        }
        (true, "'SELECT COUNT(*) FROM T WHERE (X, A) NOT IN (SELECT Y, B FROM U)'") => {
            format!("SELECT count(*) FROM {t} t(x,a) WHERE (x,a) NOT IN {u}")
        }
        (false, "'SELECT (SELECT COUNT(*) FROM T) - (SELECT COUNT(*) FROM U)'") => {
            format!("SELECT (SELECT count(*) FROM {t}) - (SELECT count(*) FROM {u})")
        }
        _ => return None,
    })
}

pub(crate) fn literal_rows(mut rest: &[&str], types: &[&str]) -> Option<String> {
    let mut rows: Vec<String> = Vec::new();
    loop {
        rest = rest.strip_prefix(&["("])?;
        let mut row: Vec<String> = Vec::new();
        for &kind in types {
            if !row.is_empty() {
                rest = rest.strip_prefix(&[","])?;
            }
            let (value, tail) = match rest {
                ["NULL", tail @ ..] if kind == TEXT_SIGNATURE => (SQL_NULL.to_owned(), tail),
                [text, tail @ ..] if kind == TEXT_SIGNATURE && script_comment(text) => {
                    (text.to_string(), tail)
                }
                ["-", n, tail @ ..] if kind == NUMBER_SIGNATURE => {
                    (format!("-{}", script_integer(n)?), tail)
                }
                [n, tail @ ..] if kind == NUMBER_SIGNATURE => (script_integer(n)?.to_owned(), tail),
                _ => return None,
            };
            row.push(value);
            rest = tail;
        }
        rows.push(format!("({})", row.join(", ")));
        rest = rest.strip_prefix(&[")"])?;
        if rest.is_empty() {
            return Some(rows.join(", "));
        }
        rest = rest.strip_prefix(&[","])?;
    }
}

pub(crate) fn metric_table<'a>(
    statement: &[&'a str],
    scope: &[&'a str],
) -> Option<MetricTable<'a>> {
    let [id, "COMMENT", "=", comment, "AS", "SELECT", rest @ ..] = statement
        .strip_prefix(&["CREATE", "TRANSIENT", "TABLE"])?
        .strip_prefix(scope)?
    else {
        return None;
    };
    let id = script_identifier(id)?;
    let mut rest = rest;
    if !script_comment(comment) {
        return None;
    }
    let mut columns: BTreeMap<&str, &str> = BTreeMap::new();
    let mut types: Vec<&str> = Vec::new();
    let mut projection: Vec<String> = Vec::new();
    loop {
        let [source, "::", kind, "AS", col, tail @ ..] = rest else {
            return None;
        };
        let col = script_identifier(col)?;
        let index = types.len() + 1;
        if *source != format!("COLUMN{index}") || columns.insert(col, *kind).is_some() {
            return None;
        }
        let cast = match *kind {
            "NUMBER" => "DECIMAL(38,0)",
            "VARCHAR" => "VARCHAR",
            _ => return None,
        };
        projection.push(format!("col{}::{cast} AS \"{col}\"", index - 1));
        types.push(*kind);
        if let Some(rows) = tail.strip_prefix(&["FROM", "VALUES"]) {
            let rows = literal_rows(rows, &types)?;

            return Some((
                id,
                columns,
                format!(
                    "CREATE TABLE \"{id}\" AS SELECT {} FROM (VALUES {rows});\nCOMMENT ON TABLE \"{id}\" IS {comment}",
                    projection.join(", ")
                ),
            ));
        }
        rest = tail.strip_prefix(&[","])?;
    }
}

pub(crate) fn metric_projection(
    query: &[&str],
    scope: &[&str],
    tables: &MetricTables<'_>,
    (kind, pair): (&str, bool),
) -> Option<String> {
    let ["SELECT", cols @ .., "FROM", _, _, _, _, id] = query else {
        return None;
    };
    query.strip_suffix(&[*id])?.strip_suffix(scope)?;
    let columns = tables.get(id)?;
    let valid = |col: &str| columns.get(col).copied() == Some(kind);
    match cols {
        [x] if !pair && valid(x) => Some(format!("(SELECT \"{x}\" FROM \"{id}\")")),
        [x, ",", a] if pair && valid(x) && valid(a) => {
            Some(format!("(SELECT \"{x}\", \"{a}\" FROM \"{id}\")"))
        }
        _ => None,
    }
}

pub(crate) fn stage_key(name: &str) -> Option<String> {
    let key = name.strip_prefix('@')?.to_ascii_uppercase();
    let mut count = 0;
    for part in key.split('.') {
        namespace_name(part)?;
        count += 1;
    }
    (count <= MAX_STAGE_PARTS).then(|| format!("@{key}"))
}

/// Read a bound file as data. Do not submit its contents to the target SQL parser.
pub(crate) fn staged_integer(
    sql: &str,
    bindings: &BTreeMap<String, String>,
) -> Option<(String, String)> {
    let text = sql.trim().trim_end_matches(';').trim_end();
    let (head, location) = text.split_once('@')?;
    if !head.eq_ignore_ascii_case("EXECUTE IMMEDIATE FROM ") {
        return None;
    }
    let (stage, file) = location.split_once('/')?;
    let key = stage_key(&format!("@{stage}"))?;
    let path = bindings.get(&key)?;
    if path.contains(['*', '?', '['])
        || !file.ends_with(".sql")
        || std::path::Path::new(path).file_name()?.to_str()? != file
    {
        return None;
    }
    let literal = path.replace('\'', "''");
    Some((
        format!(
            "SELECT IF(regexp_full_match(trim(content), '(?i)SELECT -?(0|[1-9][0-9]{{0,37}});?'), \
         CAST(regexp_extract(content, '-?[0-9]+') AS DECIMAL(38,0)), error('Expected a single integer SELECT')) \
         AS result FROM read_text('{literal}')"
        ),
        format!(
            "{key}/{file} uses the bound local file. Only a single integer SELECT is read, with output named result."
        ),
    ))
}

/// A single bound file replaces stage membership. Check the actual physical fields at read time.
pub(crate) fn infer_fields(
    sql: &str,
    bindings: &BTreeMap<String, String>,
) -> Option<(String, String)> {
    let words = projection_words(sql.trim().trim_end_matches(';'))?;
    let words = words.iter().map(String::as_str).collect::<Vec<_>>();
    let [
        "SELECT",
        "COLUMN_NAME",
        ",",
        "TYPE",
        "FROM",
        "TABLE",
        "(",
        "INFER_SCHEMA",
        "(",
        "LOCATION",
        "=>",
        source,
        ",",
        "FILE_FORMAT",
        "=>",
        format,
        ")",
        ")",
        "ORDER",
        "BY",
        "ORDER_ID",
    ] = words.as_slice()
    else {
        return None;
    };
    let stage = stage_key(source.strip_prefix('\'')?.strip_suffix('\'')?)?;
    let format = format.strip_prefix('\'')?.strip_suffix('\'')?;
    stage_key(&format!("@{format}"))?;
    let path = bindings.get(&stage)?;
    if path.contains(['*', '?', '[']) || !path.ends_with(".parquet") {
        return None;
    }
    let file = path.replace('\'', "''");
    Some((
        format!(
            "SELECT name AS COLUMN_NAME, IF(count(num_children) OVER () = 0 \
             AND count(*) OVER () = count(DISTINCT lower(name)) OVER () \
             AND bool_and(coalesce(duckdb_type IN ('INTEGER', 'BIGINT'), false)) OVER (), \
             'NUMBER(38, 0)', error('Expected flat, unique integer fields')) AS TYPE \
             FROM parquet_schema('{file}') WHERE column_id > 0 ORDER BY column_id"
        ),
        format!(
            "{stage} uses the single local Parquet file {path}. The binding must match the source format {format}."
        ),
    ))
}

fn external_column(words: &[&str]) -> Option<String> {
    let [
        name,
        "INT",
        "AS",
        "(",
        "VALUE",
        ":",
        field,
        "::",
        "INT",
        ")",
    ] = words
    else {
        return None;
    };
    let name = namespace_name(name)?;
    let field = namespace_name(field)?;
    Some(format!("{field}::DECIMAL(38,0) AS {name}"))
}

pub(crate) fn external_projection(
    words: &[&str],
    stage: &str,
    table: &[&str],
    tail: &[&str],
) -> Option<String> {
    match words {
        [
            "USING",
            "TEMPLATE",
            "(",
            "SELECT",
            "ARRAY_AGG",
            "(",
            "OBJECT_CONSTRUCT",
            "(",
            "*",
            ")",
            ")",
            "FROM",
            "TABLE",
            "(",
            "INFER_SCHEMA",
            "(",
            "LOCATION",
            "=>",
            source,
            ",",
            "FILE_FORMAT",
            "=>",
            format,
            ")",
            ")",
            ")",
        ] => {
            let source = source.strip_prefix('\'')?.strip_suffix('\'')?;
            let format = format.strip_prefix('\'')?.strip_suffix('\'')?;
            if stage_key(source)? != stage
                || stage_key(&format!("@{format}")).is_none()
                || !matches!(tail, [] | ["AUTO_REFRESH", "=", "FALSE"])
            {
                return None;
            }
            Some("*".to_owned())
        }
        [
            "(",
            key,
            "VARCHAR",
            "AS",
            "(",
            "PARSE_JSON",
            "(",
            "METADATA$EXTERNAL_TABLE_PARTITION",
            ")",
            ":",
            field,
            "::",
            "VARCHAR",
            ")",
            ",",
            rest @ ..,
            ")",
            "PARTITION",
            "BY",
            "(",
            partition,
            ")",
        ] => {
            let rest_tail = tail
                .strip_prefix(&[";", "ALTER", "EXTERNAL", "TABLE"])?
                .strip_prefix(table)?;
            let [
                "ADD",
                "PARTITION",
                "(",
                name,
                "=",
                value,
                ")",
                "LOCATION",
                folder,
            ] = rest_tail
            else {
                return None;
            };
            if key != field
                || key != partition
                || key != name
                || rest.first()? == key
                || !script_comment(value)
                || !script_comment(folder)
            {
                return None;
            }
            Some(format!(
                "{value} AS {}, {}",
                namespace_name(key)?,
                external_column(rest)?
            ))
        }
        ["(", items @ .., ")"] if tail.is_empty() => {
            let mut columns: BTreeSet<&str> = BTreeSet::new();
            let mut output: Vec<String> = Vec::new();
            for item in items.split(|s| *s == ARGUMENT_SEPARATOR) {
                if !columns.insert(*item.first()?) {
                    return None;
                }
                output.push(external_column(item)?);
            }
            Some(output.join(", "))
        }
        _ => None,
    }
}

/// Accept only complete scripts. The literal grammar rules out embedded separators.
pub(crate) fn stage_statements(sql: &str, count: usize) -> Option<Vec<&str>> {
    if count <= 1
        || !sql
            .split_ascii_whitespace()
            .any(|word| word.eq_ignore_ascii_case("stage"))
    {
        return None;
    }
    let statements = sql
        .trim_end()
        .trim_end_matches(';')
        .split(';')
        .map(str::trim)
        .collect::<Vec<_>>();
    (statements.len() == count).then_some(statements)
}

/// The accompanying table must declare its own columns without reading an existing object.
pub(crate) fn stage_table(sql: &str) -> Option<(String, String)> {
    let table = local_sql(sql)?;
    let parts = table.split_ascii_whitespace().collect::<Vec<_>>();
    let relation = local_relation(&table, &parts, &BTreeMap::new())?;
    if relation.columns.len() != STAGE_FIELDS || relation.not_null {
        return None;
    }
    Some((parts.get(2)?.to_string(), table))
}

/// Only unqualified names. The schema keeps stage files outside the local table grammar.
fn simple_name(name: &str) -> Option<&str> {
    (name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.len() <= MAX_STAGE_NAME
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
    .then_some(name)
}

pub(crate) fn local_name(name: &str) -> Option<String> {
    Some(format!("\"{}\"", simple_name(name)?.to_ascii_uppercase()))
}

pub(crate) fn stage_name(name: &str) -> Option<String> {
    Some(format!("stage_{}", simple_name(name)?.to_ascii_lowercase()))
}

/// Normalize only the statement head. A literal comment must have no escapes or expressions.
pub(crate) fn stage_head(sql: &str) -> Option<(String, Option<&str>)> {
    let Some((head, text)) = sql.split_once('\'') else {
        return Some((sql.to_ascii_uppercase(), None));
    };
    let value = text.strip_suffix('\'')?;
    (!value.is_empty()
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b' ')))
    .then(|| (head.to_ascii_uppercase(), Some(value)))
}

/// The only accepted file contains two non-null signed decimal integers per line.
pub(crate) fn stage_rows(name: &str, swap: bool) -> String {
    super::stages::delimited_rows(name, swap, "','")
}

/// Stage paths are case sensitive even though their unquoted stage names are not.
pub(crate) fn rows_file(statement: &str, path: &str) -> Option<String> {
    if !statement.contains("/rows") {
        return None;
    }
    stage_name(path.strip_prefix('@')?.strip_suffix("/ROWS")?)
}

/// Accept literal integer pairs only. A NULL or a third column would need a different CSV codec.
fn pair_insert(statement: &str) -> Option<String> {
    let sql = local_sql(statement)?;
    let (_, values) = sql.split_once('(')?;
    let (left, right) = values.strip_suffix(')')?.split_once(',')?;
    for value in [left, right] {
        let digits = value.trim().trim_start_matches('-');
        if !digits.bytes().all(|c| c.is_ascii_digit()) || digits.len() > INTEGER_DIGITS {
            return None;
        }
    }
    Some(sql)
}

/// Check all destination names before the first mutation. A schema collision must never reuse files.
pub(crate) fn stage_preflight(catalog: &StageCatalog) -> String {
    let names = catalog
        .tables
        .keys()
        .map(|key| format!("'{}'", key.trim_matches('"')))
        .collect::<Vec<_>>();
    let tables = if names.is_empty() {
        String::new()
    } else {
        format!(
            " OR EXISTS (SELECT 1 FROM information_schema.tables WHERE upper(table_name) IN ({}))",
            names.join(", ")
        )
    };
    format!(
        "SELECT error('Stage scripts require a fresh database') WHERE EXISTS (SELECT 1 FROM duckdb_databases() WHERE lower(database_name) = '{STAGE_SCHEMA}'){tables}; CREATE SCHEMA {STAGE_SCHEMA}"
    )
}

/// The file bytes, not the directory projection, own the file size.
pub(crate) fn create_stage(name: &str, directory: bool, comment: Option<&str>) -> String {
    let size = if directory {
        ", size_bytes BIGINT GENERATED ALWAYS AS (octet_length(content))"
    } else {
        ""
    };
    let create = format!(
        "CREATE TABLE {STAGE_SCHEMA}.{name} (path VARCHAR PRIMARY KEY, content BLOB NOT NULL, written_at TIMESTAMPTZ DEFAULT current_timestamp{size})"
    );
    match comment {
        Some(value) => format!(
            "BEGIN TRANSACTION; {create}; COMMENT ON TABLE {STAGE_SCHEMA}.{name} IS '{value}'; COMMIT"
        ),
        None => create,
    }
}

/// Track the file and destination separately: Snowflake may skip a file already loaded into a table.
pub(crate) fn stage_transfer(
    statement: &str,
    words: &[&str],
    mut catalog: StageCatalog,
) -> Option<(StageCatalog, String)> {
    let change = match words {
        ["INSERT", "INTO", table, ..] => {
            let state = catalog.tables.get_mut(&local_name(table)?)?;
            if *state == StageTable::Loaded {
                return None;
            }
            *state = StageTable::Populated;
            return Some((catalog, pair_insert(statement)?));
        }
        ["TRUNCATE", "TABLE", table] => {
            let state = catalog.tables.get_mut(&local_name(table)?)?;
            if *state != StageTable::Populated {
                return None;
            }
            *state = StageTable::Empty;
            return Some((catalog, local_sql(statement)?));
        }
        [
            "COPY",
            "INTO",
            path,
            "FROM",
            table,
            "FILE_FORMAT",
            "=",
            "(TYPE",
            "=",
            "CSV",
            "COMPRESSION",
            "=",
            "NONE)",
            "SINGLE",
            "=",
            "TRUE",
        ] => {
            let name = rows_file(statement, path)?;
            let (next, change) = super::stages::unload_pairs(catalog, &name, table, "','")?;
            catalog = next;
            change
        }
        ["COPY", "FILES", "INTO", target, "FROM", source] => {
            let from = stage_name(source.strip_prefix('@')?)?;
            let to = stage_name(target.strip_prefix('@')?)?;
            if catalog.stages.get(&from)? != &StageFile::Written
                || catalog.stages.insert(to.clone(), StageFile::Written) != Some(StageFile::Empty)
            {
                return None;
            }
            format!(
                "INSERT INTO {STAGE_SCHEMA}.{to} (path, content) SELECT path, content FROM {STAGE_SCHEMA}.{from}"
            )
        }
        ["COPY", "INTO", table, "FROM", source]
        | [
            "COPY",
            "INTO",
            table,
            "FROM",
            "(SELECT",
            "$2::INT,",
            "$1::INT",
            "FROM",
            source,
        ] => {
            let swap = words.contains(&"(SELECT");
            let source = if swap {
                source.strip_suffix(')')?
            } else {
                source
            };
            let name = stage_name(source.strip_prefix('@')?)?;
            let table = local_name(table)?;
            if catalog.stages.get(&name)? != &StageFile::Written
                || catalog.tables.insert(table.clone(), StageTable::Loaded)
                    != Some(StageTable::Empty)
            {
                return None;
            }
            format!("INSERT INTO {table} {}", stage_rows(&name, swap))
        }
        ["REMOVE", path] => {
            let name = rows_file(statement, path)?;
            if catalog.stages.insert(name.clone(), StageFile::Removed) != Some(StageFile::Written) {
                return None;
            }
            format!("DELETE FROM {STAGE_SCHEMA}.{name} WHERE path = 'rows'")
        }
        _ => return None,
    };
    Some((catalog, format!("BEGIN TRANSACTION; {change}; COMMIT")))
}

/// Preserve quoted spelling when computing the default search path.
fn session_words(sql: &str) -> Option<Vec<String>> {
    let Ok(tokens) = tokenize(sql, Dialect::Snowflake) else {
        return None;
    };
    Some(
        tokens
            .iter()
            .filter(|token| token.kind != sqlbabel_tokenize::TokenKind::Whitespace)
            .map(|token| token.text(sql))
            .map(|word| {
                if word.starts_with(['"', '\'']) {
                    word.to_owned()
                } else {
                    word.to_ascii_uppercase()
                }
            })
            .collect(),
    )
}

/// A fresh database has PUBLIC. Only allow switches into schemas created here.
pub(crate) fn session_names(sql: &str) -> Option<Vec<String>> {
    let words = session_words(sql)?;
    let words = words.iter().map(String::as_str).collect::<Vec<_>>();
    let mut statements = words.split(|word| *word == TERMINATOR);
    let create = statements.next()?;
    let ["CREATE", "TRANSIENT", "DATABASE", db, ..] = create else {
        return None;
    };
    let database = namespace_name(db)?;
    let (mut databases, mut output) =
        create_or_drop_namespace(BTreeMap::new(), Vec::new(), create)?;
    let schemas = databases.get_mut(db)?;
    let mut selected = None;
    for statement in statements {
        let schema = match statement {
            [
                "CREATE",
                "TRANSIENT",
                "SCHEMA",
                parent,
                ".",
                schema,
                rest @ ..,
            ] if parent == db && matches!(rest, [] | ["DATA_RETENTION_TIME_IN_DAYS", "=", "0"]) => {
                let bare = schema
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .unwrap_or(schema);
                namespace_name(&bare.to_ascii_uppercase())?;
                if schemas
                    .keys()
                    .any(|key| key.trim_matches('"').eq_ignore_ascii_case(bare))
                {
                    return None;
                }
                schemas.insert(schema, BTreeMap::new());
                output.push(format!("CREATE SCHEMA {database}.\"{bare}\""));
                *schema
            }
            ["USE", "DATABASE", parent] if parent == db => "PUBLIC",
            ["USE", "SCHEMA", parent, ".", schema]
                if parent == db && schemas.contains_key(schema) =>
            {
                *schema
            }
            ["SELECT", fields @ ..] => {
                output.push(context_projection(Some((db, selected?)), None, fields)?);
                continue;
            }
            _ => return None,
        };
        selected = Some(schema);
        output.push(format!("USE {database}.\"{}\"", schema.trim_matches('"')));
    }
    selected.map(|_| output)
}

/// A caller can declare either name independently. Neither implies a search path.
pub(crate) fn session_projection(
    sql: &str,
    options: &sqlbabel_convert::snowflake::conversion::models::ConversionOptions,
) -> Option<Vec<String>> {
    if options.current_database.is_none() && options.current_schema.is_none() {
        return None;
    }
    let words = session_words(sql.trim().trim_end_matches(';'))?;
    let words = words.iter().map(String::as_str).collect::<Vec<_>>();
    let fields = words.strip_prefix(&["SELECT"])?;
    let query = context_projection(None, Some(options), fields)?;
    Some(vec![query])
}

/// Snowflake lists the active schema before PUBLIC, suppressing duplicates.
fn context_projection(
    local: Option<(&str, &str)>,
    declared: Option<&sqlbabel_convert::snowflake::conversion::models::ConversionOptions>,
    fields: &[&str],
) -> Option<String> {
    let mut columns: Vec<String> = Vec::new();
    for field in fields.split(|word| *word == ARGUMENT_SEPARATOR) {
        let [function, "(", ")", suffix @ ..] = field else {
            return None;
        };
        let expression = match (*function, local) {
            ("CURRENT_DATABASE" | "CURRENT_SCHEMA", Some(_)) => format!("{function}()"),
            ("CURRENT_DATABASE", None) => format!(
                "'{}'",
                declared?.current_database.as_ref()?.replace('\'', "''")
            ),
            ("CURRENT_SCHEMA", None) => format!(
                "'{}'",
                declared?.current_schema.as_ref()?.replace('\'', "''")
            ),
            ("CURRENT_SCHEMAS", Some((db, "PUBLIC"))) => format!(r#"'["{db}.PUBLIC"]'"#),
            ("CURRENT_SCHEMAS", Some((db, schema))) => {
                let first = serde_json::Value::String(format!("{db}.{schema}"));
                format!(r#"'[{first}, "{db}.PUBLIC"]'"#)
            }
            _ => return None,
        };
        columns.push(match suffix {
            [] => format!("{expression} AS \"{function}()\""),
            ["=", text, "AS", alias] if local.is_some() => {
                let value = text.strip_prefix('\'')?.strip_suffix('\'')?;
                if value.contains(['\'', '\\']) {
                    return None;
                }
                format!("{expression} = {text} AS {}", namespace_name(alias)?)
            }
            _ => return None,
        });
    }
    Some(format!("SELECT {}", columns.join(", ")))
}

/// Only fold a scoped WEEK_START change when UNSET restores the pinned profile.
pub(crate) fn week_reads(sql: &str) -> Option<Vec<String>> {
    let words = session_words(sql.trim().trim_end_matches(';'))?;
    let words = words.iter().map(String::as_str).collect::<Vec<_>>();
    let mut start = None;
    let mut observed = false;
    let mut restored = false;
    let mut output: Vec<String> = Vec::new();
    for statement in words.split(|word| *word == crate::analysis::constants::TERMINATOR) {
        match statement {
            ["ALTER", "SESSION", "SET", "WEEK_START", "=", value]
                if start.is_none()
                    && !restored
                    && matches!(*value, "1" | "2" | "3" | "4" | "5" | "6" | "7") =>
            {
                start = Some(*value)
            }
            ["ALTER", "SESSION", "UNSET", "WEEK_START"] if observed && start.is_some() => {
                start = None;
                restored = true;
            }
            ["SELECT", "DAYOFWEEK", "(", "DATE", literal, ")"] => {
                let date = literal.strip_prefix('\'')?.strip_suffix('\'')?;
                if !matches!(
                    date.as_bytes(),
                    [b'1' | b'2', _, _, _, b'-', _, _, b'-', _, _]
                ) || !date
                    .bytes()
                    .enumerate()
                    .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
                {
                    return None;
                }
                let day = format!("dayofweek(DATE '{date}')");
                let expression = match start {
                    Some(value) => {
                        observed = true;
                        format!("(({day} + 7 - {value}) % 7) + 1")
                    }
                    None => day,
                };
                output.push(format!(
                    "SELECT CAST({expression} AS DECIMAL(2,0)) AS \"DAYOFWEEK(DATE '{date}')\""
                ));
            }
            _ => return None,
        }
    }
    restored.then_some(output)
}
