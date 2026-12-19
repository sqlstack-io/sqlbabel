//! Snowflake result types and isolated replay of Snowflake's local integer table and view fixtures.

use sqlbabel_convert::snowflake::analysis::models::Analysis;
use sqlbabel_evidence::cases::models::{CatalogueKind, LoadedCase};
use sqlbabel_evidence::constants::NO_EFFECT_RULE;
use sqlbabel_evidence::dialects::types::EvidenceProfile;
use sqlbabel_evidence::snowflake::profile::models::SnowflakeEvidence;
use sqlbabel_evidence::verify::models::EffectConversion;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::analysis::constants::{MAX_STAGE_NAME, STATEMENT_REFUSAL, VIEW};
use crate::analysis::main::local_script::local_script;
use crate::analysis::main::stage_script::stage_script;
use crate::analysis::models::LocalRelation;
use std::collections::{BTreeMap, BTreeSet};

/// Resolve a local CREATE, refusing LIKE when an empty CTAS would lose a NOT NULL constraint.
pub(crate) fn local_relation<'a>(
    sql: &'a str,
    words: &[&'a str],
    objects: &BTreeMap<&str, LocalRelation<'a>>,
) -> Option<LocalRelation<'a>> {
    match words {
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
    if effect
        .state
        .iter()
        .any(|probe| probe.catalogue == Some(CatalogueKind::Stages))
    {
        if !effect
            .state
            .iter()
            .all(|probe| probe.catalogue == Some(CatalogueKind::Stages))
        {
            return refused();
        }
        let Some(mut setup) = stage_script(&source.join(";\n"), source.len()) else {
            return refused();
        };
        let statements = setup.split_off(case.setup.len());
        return EffectConversion::Converted {
            setup,
            statements,
            probes: effect
                .state
                .iter()
                .map(|probe| stage_probe(&probe.names))
                .collect(),
            provenance: Box::default(),
        };
    }
    let converted = if effect.state.iter().any(|probe| probe.table.is_some()) {
        local_script(&source.join(";\n"), source.len())
    } else {
        source.into_iter().map(local_sql).collect()
    };
    let Some(mut setup) = converted else {
        return refused();
    };
    let statements = setup.split_off(case.setup.len());
    let probes = effect
        .state
        .iter()
        .map(|probe| SnowflakeEvidence.probe_sql(probe))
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
    local_relation(&table, &parts, &BTreeMap::new())?;
    Some((parts.get(2)?.to_string(), table))
}

/// Only unqualified names. The colon keeps the file store outside the local table grammar.
pub(crate) fn stage_name(name: &str) -> Option<String> {
    (name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.len() <= MAX_STAGE_NAME
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
    .then(|| format!("\"stage:{}\"", name.to_ascii_uppercase()))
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

/// Read the actual file stores and their comments, including absence after a rename or drop.
fn stage_probe(names: &[String]) -> String {
    let stores = names
        .iter()
        .map(|name| format!("'stage:{}'", name.to_ascii_uppercase().replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "SELECT lower(substr(table_name, 7)) AS name, 'Internal Named' AS stage_type, comment FROM duckdb_tables() WHERE temporary AND database_name = 'temp' AND schema_name = 'main' AND table_name IN ({stores}) ORDER BY 1"
    )
}
