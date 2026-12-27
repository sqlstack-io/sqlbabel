//! Recognize complete DuckDB expressions as step calls without trusting user-written calls.

use crate::duckdb::conversion::_helpers::support::tree::outside;
use serde_json::Value;
#[cfg(feature = "clickhouse")]
use sqlbabel_blocks::times::main::nanosecond_date::nanosecond_date as date_operand;
use sqlbabel_blocks::weekdays::main::weekday::weekday as weekday_operands;
use sqlbabel_diagnostics::refusals::models::Refusal;

pub(crate) fn template(sql: &str) -> Value {
    parsed_expression(sql).unwrap_or_default()
}

/// Only a complete shift, including the failing INTEGER cast, may supply a step's operands and error text.
pub(crate) fn weekday(node: &Value) -> Option<[Value; 4]> {
    weekday_operands(node, template)
}

/// The timestamp of an exact floor-to-microseconds followed by a date cast, including before 1970.
#[cfg(feature = "clickhouse")]
pub(crate) fn nanosecond_date(node: &Value) -> Option<&Value> {
    date_operand(node, template)
}

pub(crate) fn parsed_expression(sql: &str) -> Result<Value, Refusal> {
    let parsed = sqlbabel_parse::duckdb::parse(&format!("SELECT {sql}"))
        .map_err(|_| outside("expression", "invalid step template".to_owned()))?;
    let [statement] = parsed.statements.as_slice() else {
        return Err(outside("expression", "invalid step template".to_owned()));
    };
    let mut tree = serde_json::to_value(statement)
        .map_err(|_| outside("expression", "invalid step template".to_owned()))?;
    if !parsed.gaps.is_empty() {
        return Ok(Value::Null);
    }
    Ok(tree["select"]["expressions"][0].take())
}
