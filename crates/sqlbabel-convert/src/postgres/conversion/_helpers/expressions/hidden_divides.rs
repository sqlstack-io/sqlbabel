//! Operations whose divide by zero DuckDB could miss beside a NULL.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::analysis::constants::HELD_OPERANDS;
use crate::analysis::main::beside_a_divide::can_divide_by_zero;
use crate::postgres::conversion::_helpers::expressions::dispatch::{by_kind, expression};
use crate::postgres::conversion::_helpers::support::scope::{Scope, Site};
use crate::postgres::conversion::constants::SOURCE_DIVIDES;
use crate::postgres::conversion::models::Emitted;

/// An operation of `kind`, one of whose `operands` can divide by zero while another is NULL; `None` where DuckDB already notices. DuckDB works out the first operand, then skips the rest for rows that are all NULL so far. So the divide goes first where an operation on whole numbers reads the same either way round. Otherwise a list holds every operand before any is used.
pub(crate) fn worked_out(
    (kind, payload): (&str, &Value),
    operands: &[String],
    site: Site<'_>,
) -> Result<Option<Emitted>, Refusal> {
    let fails = |operand: &String| {
        payload
            .pointer(operand)
            .is_some_and(|operand| can_divide_by_zero(operand, SOURCE_DIVIDES))
    };
    if !operands[1..].iter().any(fails) {
        return Ok(None);
    }
    let values: Vec<Emitted> = operands
        .iter()
        .filter_map(|operand| payload.pointer(operand))
        .map(|operand| expression(operand, site))
        .collect::<Result<_, _>>()?;
    let (left, right) = (&payload["left"], &payload["right"]);
    let turned = match kind {
        "add" | "mul" | "eq" | "neq" => Some(kind),
        "lt" => Some("gt"),
        "lte" => Some("gte"),
        "gt" => Some("lt"),
        "gte" => Some("lte"),
        _ => None,
    };
    if let Some(turned) = turned
        && !fails(&operands[0])
        && values.iter().all(|value| value.data_type.is_integral())
    {
        return expression(&json!({turned: {"left": right, "right": left}}), site).map(Some);
    }
    let held: Vec<String> = values
        .iter()
        .enumerate()
        .map(|(index, value)| format!("'o{index}': {}", value.sql))
        .collect();
    let members: Vec<Emitted> = values
        .into_iter()
        .enumerate()
        .map(|(index, value)| Emitted {
            sql: format!("struct_extract({HELD_OPERANDS}, 'o{index}')"),
            ..value
        })
        .collect();
    let (operation, scope) = on_held(payload, operands, &members, site.scope);
    let inner = Site {
        scope: &scope,
        ..site
    };
    let result = by_kind((kind, &operation), inner)?;
    Ok(Some(Emitted {
        sql: format!(
            "list_transform([{{{}}}], lambda {HELD_OPERANDS}: {})[1]",
            held.join(", "),
            result.sql
        ),
        ..result
    }))
}

/// `payload` with each of `operands` read as a column, and the scope in which that column is its converted value.
fn on_held(
    payload: &Value,
    operands: &[String],
    values: &[Emitted],
    scope: &Scope,
) -> (Value, Scope) {
    let mut operation = payload.clone();
    let mut scope = scope.clone();
    scope.held = Vec::new();
    for (index, (operand, value)) in operands.iter().zip(values).enumerate() {
        let name = format!("o{index}");
        if let Some(place) = operation.pointer_mut(operand) {
            *place = json!({"column": {"name": {"name": name}}});
        }
        scope.held.push((name, value.clone()));
    }
    (operation, scope)
}
