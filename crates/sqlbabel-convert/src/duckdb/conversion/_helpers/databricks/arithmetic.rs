//! Arithmetic calls and infix operators share DuckDB's result type and overflow boundary.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::cast_type;
use crate::duckdb::conversion::_helpers::expressions::operators::{Arithmetic, decimal_type};
use crate::duckdb::conversion::_helpers::support::tree::outside;
use crate::duckdb::conversion::constants::{ARITHMETIC_RULE, INT64_DECIMAL_WIDTH};
use crate::duckdb::conversion::models::DuckdbType;

pub(super) fn arithmetic(
    kind: &str,
    (left, a): &(String, DuckdbType),
    (right, b): &(String, DuckdbType),
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    use DuckdbType::{Decimal, Double};
    let _rule = log.rule(ARITHMETIC_RULE);
    let (symbol, op) = match kind {
        "add" => ("+", Arithmetic::Add),
        "sub" | "subtract" => ("-", Arithmetic::Subtract),
        "mul" | "multiply" => ("*", Arithmetic::Multiply),
        _ => return Err(outside(kind, "unsupported arithmetic operator".to_owned())),
    };
    let sql = format!("({left} {symbol} {right})");
    match (*a, *b) {
        (DuckdbType::INTEGER | DuckdbType::BIGINT | Double, _) if a == b => Ok((sql, *a)),
        (Decimal { precision: p, .. }, Decimal { precision: q, .. })
            if p.max(q) <= INT64_DECIMAL_WIDTH =>
        {
            let ty = decimal_type(op, *a, *b);
            let spelling = cast_type(ty, ty)?;
            Ok((format!("CAST({sql} AS {spelling})"), ty))
        }
        _ => Err(outside(
            kind,
            format!("no exact Databricks arithmetic for {a:?} and {b:?}"),
        )),
    }
}
