//! Statements that change nothing a probe or a later statement reads, on a table the case created: computing its statistics and refreshing what Databricks cached of its files.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::effects::catalog::{Catalog, object_name, plain_name};
use crate::databricks::conversion::_helpers::support::tree::{refused, refused_syntax};
use crate::databricks::conversion::constants::{
    ANALYZE_STATISTICS, ANALYZE_TABLE_KEY, INERT_STATEMENT, MAINTENANCE_RULE, REFRESH_TABLE_KEY,
};

/// `ANALYZE TABLE name COMPUTE STATISTICS [FOR ALL COLUMNS]` and `REFRESH TABLE name`, read from a utility statement's operands: the table and then, for ANALYZE, the statistics it computes.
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
