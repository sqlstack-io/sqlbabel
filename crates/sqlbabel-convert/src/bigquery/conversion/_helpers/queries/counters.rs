//! Finite recursive integer sequences, including the first value that fails the step predicate.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::functions::windows::count;
use crate::bigquery::conversion::_helpers::queries::query::Relation;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, flag, identifier, list, quoted, refused, understood,
};
use crate::bigquery::conversion::constants::RECURSION_LIMIT;
use crate::bigquery::conversion::models::BigqueryType;

/// `SELECT start AS n UNION ALL SELECT n + step FROM r WHERE n < stop` with a positive step.
pub(crate) fn counter(cte: &Value) -> Result<(String, Relation), Refusal> {
    let unsupported = || {
        refused("with", "no rule converts this recursive CTE; a counter must terminate within BigQuery's iteration limit".to_owned())
    };
    let cte = understood(cte, "cte", &["alias", "this"])?;
    let table = identifier(field(cte, "alias"))?;
    let union = understood(
        &field(cte, "this")["union"],
        "union",
        &["left", "right", "all"],
    )?;
    if !flag(union, "all") {
        return Err(unsupported());
    }
    let seed = understood(&field(union, "left")["select"], "select", &["expressions"])?;
    let next = understood(
        &field(union, "right")["select"],
        "select",
        &["expressions", "from", "where_clause"],
    )?;
    let from = understood(field(next, "from"), "from", &["expressions"])?;
    let ([initial], [update], [source]) = (
        list(seed, "expressions"),
        list(next, "expressions"),
        list(from, "expressions"),
    ) else {
        return Err(unsupported());
    };
    let source = understood(&source["table"], "table", &["name"])?;
    let initial = understood(&initial["alias"], "alias", &["this", "alias"])?;
    let name = identifier(field(initial, "alias"))?;
    let add = understood(&update["add"], "add", &["left", "right"])?;
    let filter = understood(field(next, "where_clause"), "where_clause", &["this"])?;
    let limit = understood(&field(filter, "this")["lt"], "lt", &["left", "right"])?;
    if !table.eq_ignore_ascii_case(&identifier(field(source, "name"))?) {
        return Err(unsupported());
    }
    for expression in [add, limit] {
        let column = understood(&field(expression, "left")["column"], "column", &["name"])?;
        if !name.eq_ignore_ascii_case(&identifier(field(column, "name"))?) {
            return Err(unsupported());
        }
    }
    let start = count(field(initial, "this")).ok_or_else(unsupported)?;
    let step = count(field(add, "right"))
        .filter(|n| *n > 0 && *n <= i64::MAX.unsigned_abs())
        .ok_or_else(unsupported)?;
    let stop = count(field(limit, "right")).ok_or_else(unsupported)?;
    let steps = stop.saturating_sub(start).div_ceil(step);
    let last = steps
        .checked_mul(step)
        .and_then(|delta| start.checked_add(delta))
        .ok_or_else(unsupported)?;
    if steps >= RECURSION_LIMIT || last > i64::MAX.unsigned_abs() {
        return Err(unsupported());
    }
    let sql = format!(
        "{}({}) AS (SELECT * FROM generate_series({start}, {last}, {step}))",
        quoted(&table),
        quoted(&name)
    );
    Ok((sql, (table, vec![(name, BigqueryType::Int64)])))
}
