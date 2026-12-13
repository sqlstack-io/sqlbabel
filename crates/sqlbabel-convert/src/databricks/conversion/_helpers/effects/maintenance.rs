//! Statements that change nothing a probe or a later statement reads, on a table the case created: computing its statistics, refreshing what Databricks cached of its files, and syncing its metadata to the catalog.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use serde_json::json;

use crate::databricks::conversion::_helpers::effects::catalog::{Catalog, object_name, plain_name};
use crate::databricks::conversion::_helpers::queries::query::defined_query;
use crate::databricks::conversion::_helpers::support::tree::{node_kind, refused, refused_syntax};
use crate::databricks::conversion::constants::{
    ANALYZE_STATISTICS, ANALYZE_TABLES_COMPUTED, ANALYZE_TABLES_STATISTICS, INERT_STATEMENT,
    MAINTENANCE_RULE, NOSCAN_OPTION,
};
use crate::databricks::statement_keys::constants::{
    ANALYZE_TABLE_KEY, REFRESH_TABLE_KEY, REPAIR_TABLE_KEY,
};

/// `ANALYZE TABLE name COMPUTE STATISTICS [FOR ALL COLUMNS]`, `REFRESH TABLE name` and `[MSCK] REPAIR TABLE name SYNC METADATA`, read from a utility statement's operands: the table and then, for ANALYZE, the statistics it computes.
pub(crate) fn table_maintenance(
    kind: &str,
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let _rule = log.rule(MAINTENANCE_RULE);
    let statistics: Vec<&str> = operands
        .iter()
        .skip(1)
        .filter_map(|operand| {
            operand
                .pointer("/property/this/var/this")
                .and_then(Value::as_str)
        })
        .collect();
    let read = match (kind, operands.first(), statistics.as_slice()) {
        ("ANALYZE TABLE", Some(table), [computed]) if ANALYZE_STATISTICS.contains(computed) => {
            Some((table, ANALYZE_TABLE_KEY))
        }
        ("REFRESH TABLE", Some(table), []) if operands.len() == 1 => {
            Some((table, REFRESH_TABLE_KEY))
        }
        ("REPAIR TABLE" | "MSCK REPAIR TABLE", Some(table), ["SYNC METADATA"])
            if operands.len() == 2
                && operands[1].pointer("/property/value") == Some(&Value::Null) =>
        {
            Some((table, REPAIR_TABLE_KEY))
        }
        _ => None,
    };
    match read {
        Some((table, key)) if list_free(operands) => {
            defined_table(&object_name(table)?, ("utility_statement", key), catalog)
        }
        _ => Err(refused(
            "utility_statement",
            format!("no rule reads this {kind}"),
        )),
    }
}

/// `ANALYZE TABLES [{IN | FROM} schema] COMPUTE STATISTICS [NOSCAN]` of the session's schema or one the case created: statistics, which change no rows, so nothing.
pub(crate) fn analyze_tables(
    kind: &str,
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let _rule = log.rule(MAINTENANCE_RULE);
    catalog.outside_transaction("utility_statement")?;
    let words = |operand: &Value| {
        operand
            .pointer("/property/this/var/this")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let schema = match (kind, operands) {
        (ANALYZE_TABLES_COMPUTED, []) => None,
        (ANALYZE_TABLES_COMPUTED, [noscan])
            if words(noscan) == NOSCAN_OPTION && valued(noscan).is_none() =>
        {
            None
        }
        (_, [computed])
            if ANALYZE_TABLES_STATISTICS.contains(&words(computed).as_str())
                && valued(computed).is_none() =>
        {
            None
        }
        (_, [schema, computed])
            if matches!(words(schema).as_str(), "IN" | "FROM")
                && ANALYZE_TABLES_STATISTICS.contains(&words(computed).as_str())
                && valued(computed).is_none() =>
        {
            valued(schema)
        }
        _ => {
            return Err(refused(
                "utility_statement",
                "no rule reads this ANALYZE TABLES".to_owned(),
            ));
        }
    };
    if let Some(schema) = schema {
        let name = object_name(schema)?;
        if catalog.position.is_some() || name.contains('.') || catalog.schema(&name).is_none() {
            return Err(refused(
                "utility_statement",
                format!(
                    "no rule converts ANALYZE TABLES of `{name}`, a schema this script does not create in its own catalog"
                ),
            ));
        }
    }
    Ok(INERT_STATEMENT.to_owned())
}

/// `CACHE SELECT columns FROM table [WHERE condition]` of a table the case created: Databricks caches what the query reads of the table's files, which changes nothing a later read sees, so nothing once the query converts.
pub(crate) fn cache_select(
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let _rule = log.rule(MAINTENANCE_RULE);
    catalog.outside_transaction("utility_statement")?;
    let unread = || {
        refused(
            "utility_statement",
            "no rule reads this CACHE SELECT".to_owned(),
        )
    };
    let mut expressions: Vec<Value> = Vec::new();
    let mut from: Option<&Value> = None;
    let mut condition: Option<&Value> = None;
    for operand in operands {
        let words = operand
            .pointer("/property/this/var/this")
            .and_then(Value::as_str);
        let value = operand.pointer("/property/value");
        match (words, value) {
            (None, _) if from.is_none() => expressions.push(operand.clone()),
            (Some("FROM"), Some(table)) if from.is_none() && !expressions.is_empty() => {
                from = Some(table)
            }
            (Some("WHERE"), Some(test)) if from.is_some() && condition.is_none() => {
                condition = Some(test)
            }
            _ => return Err(unread()),
        }
    }
    let Some(table) = from.filter(|table| matches!(node_kind(table), Some(("table", _)))) else {
        return Err(unread());
    };
    let name = object_name(table)?;
    catalog.table(&name, "utility_statement")?;
    catalog.lasting(&name, "utility_statement")?;
    let select = json!({"select": {
        "expressions": expressions,
        "from": {"expressions": [table]},
        "where_clause": condition.map(|test| json!({"this": test})),
    }});
    defined_query(&select, log, &catalog.readable())?;
    Ok(INERT_STATEMENT.to_owned())
}

/// The value of the utility operand `operand`, none when it is null.
pub(crate) fn valued(operand: &Value) -> Option<&Value> {
    operand
        .pointer("/property/value")
        .filter(|value| !value.is_null())
}

/// Whether the operands hold no list, such as a column or partition list, that no rule reads.
fn list_free(operands: &[Value]) -> bool {
    operands
        .iter()
        .all(|operand| operand.get("table").is_some() || operand.get("property").is_some())
}

/// Nothing, for the table `name` the case created outside a transaction; another is refused, as Databricks raises an error DuckDB would not, a table the case did not create under the statement's key `key`.
fn defined_table(
    name: &str,
    (kind, key): (&str, &str),
    catalog: &Catalog,
) -> Result<String, Refusal> {
    catalog.outside_transaction(kind)?;
    let name = match name.contains('.') {
        true => name.to_owned(),
        false => plain_name(name, kind)?,
    };
    catalog
        .table(&name, kind)
        .map_err(|refusal| refused_syntax(key, refusal.reason))?;
    catalog
        .lasting(&name, kind)
        .map_err(|refusal| refused_syntax(key, refusal.reason))?;
    Ok(INERT_STATEMENT.to_owned())
}
