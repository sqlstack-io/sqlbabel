//! Snowflake result types and isolated replay of Snowflake's local integer table and view fixtures.

use crate::analysis::constants::{
    ARGUMENT_SEPARATOR, MAX_ROUTINE_COMMENT, MAX_ROUTINE_DIGITS, MAX_ROUTINE_NAME,
    NUMBER_SIGNATURE, SQL_NULL,
};
use sqlbabel_convert::snowflake::analysis::models::Analysis;
use sqlbabel_evidence::cases::models::{CatalogueKind, LoadedCase};
use sqlbabel_evidence::constants::NO_EFFECT_RULE;
use sqlbabel_evidence::dialects::types::EvidenceProfile;
use sqlbabel_evidence::snowflake::profile::models::SnowflakeEvidence;
use sqlbabel_evidence::verify::models::EffectConversion;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_syntax::Dialect;
use sqlbabel_syntax_snowflake::tokenize;
use sqlbabel_tokenize::TokenKind;

use crate::analysis::constants::{STATEMENT_REFUSAL, VIEW};
use crate::analysis::main::local_script::local_script;
use crate::analysis::models::LocalRelation;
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
            (from.view_source.is_none() && !from.not_null).then(|| LocalRelation {
                columns: from.columns.clone(),
                view_source: None,
                not_null: false,
            })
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
            if !limit.is_empty() && (from.not_null || from.view_source.is_some()) {
                return None;
            }
            Some(LocalRelation {
                columns: from.columns.clone(),
                view_source: (*kind == VIEW).then_some(*source),
                not_null: false,
            })
        }
        ["CREATE", "TABLE", _, ..] => {
            let (_, definitions) = sql.split_once(" (")?;
            let mut columns: BTreeSet<&str> = BTreeSet::new();
            for definition in definitions.split(", ") {
                if !columns.insert(definition.split_once(' ')?.0) {
                    return None;
                }
            }
            Some(LocalRelation {
                columns,
                view_source: None,
                not_null: definitions.contains(" NOT NULL"),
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
    let converted = if effect.state.iter().any(|probe| probe.table.is_some()) {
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
            table(name)?.columns.contains(column).then_some(())
        }
        ["COMMENT", "ON", kind, name, "IS", ..] => {
            ((*kind == VIEW) == objects.get(name)?.view_source.is_some()).then_some(())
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

/// Keep the same literal in both dialects without interpreting escapes.
pub(crate) fn routine_comment(text: &str) -> bool {
    text.len() <= MAX_ROUTINE_COMMENT
        && text
            .strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
            .is_some_and(|s| s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b' '))
}

pub(crate) fn routine_identifier(text: &str) -> Option<&str> {
    (text.len() <= MAX_ROUTINE_NAME
        && text.as_bytes().first()?.is_ascii_alphabetic()
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !matches!(
            text,
            "TRUE" | "FALSE" | "NULL" | "USER" | "SYSDATE" | "LOCALTIME" | "LOCALTIMESTAMP"
        )
        && !text.starts_with("CURRENT_"))
    .then_some(text)
}

pub(crate) fn routine_integer(text: &str) -> Option<&str> {
    (text.bytes().all(|b| b.is_ascii_digit())
        && !text.is_empty()
        && text.len() <= MAX_ROUTINE_DIGITS)
        .then_some(text)
}

fn addition<'a>(body: &'a str, arg: &str, table: bool) -> Option<&'a str> {
    let sql = body.strip_prefix('\'')?.strip_suffix('\'')?;
    let words = sql.split_ascii_whitespace().collect::<Vec<_>>();
    let arg = routine_identifier(arg)?;
    match words.as_slice() {
        [x, "+", n] if !table && x.eq_ignore_ascii_case(arg) => routine_integer(n),
        [select, x, union, all, second, y, "+", n]
            if table
                && x.eq_ignore_ascii_case(arg)
                && y.eq_ignore_ascii_case(arg)
                && select.eq_ignore_ascii_case("SELECT")
                && second.eq_ignore_ascii_case("SELECT")
                && union.eq_ignore_ascii_case("UNION")
                && all.eq_ignore_ascii_case("ALL") =>
        {
            routine_integer(n)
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
                || routine_integer(value).is_some())
        {
            return None;
        }
        expressions.push(format!("\"{name}\"({value})"));
    }
    Some(format!("SELECT {}", expressions.join(", ")))
}
/// Match complete token sequences, keeping string bodies and comments case sensitive.
pub(crate) fn routine_words(sql: &str) -> Option<Vec<String>> {
    if !sql.trim_start().get(..6)?.eq_ignore_ascii_case("CREATE") {
        return None;
    }
    let Ok(tokens) = tokenize(sql, Dialect::Snowflake) else {
        return None;
    };
    let words: Vec<String> = tokens
        .iter()
        .filter(|t| matches!(t.kind, TokenKind::Significant(_)))
        .map(|t| {
            let text = t.text(sql);
            if text.starts_with('\'') {
                text.to_owned()
            } else {
                text.to_ascii_uppercase()
            }
        })
        .collect();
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
            let Ok(width) = routine_integer(precision)?.parse::<u8>() else {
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
            let col = routine_identifier(col)?;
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
            let factor = routine_integer(
                expr.strip_prefix(routine_identifier(arg)?)?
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
