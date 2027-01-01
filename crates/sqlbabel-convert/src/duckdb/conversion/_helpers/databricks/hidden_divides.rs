//! Operations whose divide by zero Databricks could miss beside a NULL.

use serde_json::{Value, json};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{converted, expression};
use crate::duckdb::conversion::_helpers::queries::relations::holds_kind;
use crate::duckdb::conversion::constants::UNNOTICED_DIVIDE_DIVERGENCE;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

/// The lambda parameter that holds the operands.
const HELD: &str = "held";

/// `node`, one of whose `operands` can divide by zero while another is NULL. Databricks can skip an operand beside a NULL, so a struct holds every operand before any is used. It takes no subquery there: the operation then stays bare and the difference is logged.
pub(super) fn worked_out(
    node: &Value,
    (kind, payload): (&str, &Value),
    operands: &[String],
    (columns, log): (&DatabricksInput, &ProvenanceLog),
) -> Result<(String, DuckdbType), Refusal> {
    if holds_kind(payload, &["subquery", "exists"]) {
        log.divergence(UNNOTICED_DIVIDE_DIVERGENCE, &format!("node:{kind}"));
        return converted(node, (kind, payload), columns, log);
    }
    let mut operation = payload.clone();
    let mut values: Vec<String> = Vec::new();
    let mut held = DatabricksInput {
        relation: Some((HELD.to_owned(), HELD.to_owned())),
        ..DatabricksInput::default()
    };
    for (index, operand) in operands.iter().enumerate() {
        let Some(place) = operation.pointer_mut(operand) else {
            continue;
        };
        let (sql, data_type) = expression(place, columns, log)?;
        let name = format!("o{index}");
        *place = json!({"column": {"name": {"name": name}, "table": {"name": HELD}}});
        values.push(format!("{sql} AS `{name}`"));
        held.columns.push((name, data_type));
    }
    let (sql, data_type) = expression(&json!({kind: operation}), &held, log)?;
    Ok((
        format!(
            "TRANSFORM(ARRAY(STRUCT({})), {HELD} -> {sql})[0]",
            values.join(", ")
        ),
        data_type,
    ))
}
