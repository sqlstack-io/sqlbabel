//! `EUCLIDEAN_DISTANCE` and `COSINE_DISTANCE` of two `ARRAY<FLOAT64>`: BigQuery sums the products of the elements in order in doubles, then takes square roots, as DuckDB's `list_reduce` does, so the result is exact. BigQuery raises where a step of finite operands overflows, which the converted SQL checks only where the result is not finite.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::support::guards::guarded;
use crate::bigquery::conversion::_helpers::support::tree::outside_function;
use crate::bigquery::conversion::constants::{
    DISTANCE_EMPTY_ERROR, DISTANCE_LENGTH_ERROR, DISTANCE_NULL_ERROR, DISTANCE_SCALE_ERROR,
    DISTANCE_ZERO_ERROR, FLOAT_OVERFLOW_ERROR,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// `name(values)` where `name` is a distance function; `None` otherwise.
pub(crate) fn distance_call(name: &str, values: &[Emitted]) -> Option<Result<Emitted, Refusal>> {
    if !matches!(name, "EUCLIDEAN_DISTANCE" | "COSINE_DISTANCE") {
        return None;
    }
    let [a, b] = values else {
        return Some(Err(outside_function(
            name,
            format!("no rule converts {name} with {} arguments", values.len()),
        )));
    };
    if !values.iter().all(|value| {
        matches!(
            value.data_type,
            BigqueryType::ArrayFloat64 | BigqueryType::Null
        )
    }) {
        return Some(Err(outside_function(
            name,
            format!(
                "no rule converts {name} of {} and {}, only of ARRAY<FLOAT64>",
                a.data_type.name(),
                b.data_type.name()
            ),
        )));
    }
    if values
        .iter()
        .any(|value| value.constant == Some(Constant::Null))
    {
        return Some(Ok(null_of(BigqueryType::Float64)));
    }
    let (a, b) = (&a.sql, &b.sql);
    let sum = |terms: &str| format!("list_reduce({terms}, lambda s, v: s + v, CAST(0 AS DOUBLE))");
    let checked_sum = |terms: &str| {
        format!(
            "list_reduce({terms}, lambda s, v: CASE WHEN isfinite(s) AND isfinite(v) AND NOT isfinite(s + v) THEN NULL ELSE s + v END, CAST(0 AS DOUBLE)) IS NULL"
        )
    };
    let checked = |left: &str, right: &str, value: &str| {
        format!(
            "CASE WHEN isfinite({left}) AND isfinite({right}) AND NOT isfinite({value}) THEN NULL ELSE {value} END"
        )
    };
    let mut checks: Vec<(Option<Vec<String>>, &str)> = vec![
        (
            Some(vec![format!("len({a}) <> len({b})")]),
            DISTANCE_LENGTH_ERROR,
        ),
        (
            Some(vec![format!(
                "list_count({a}) < len({a}) OR list_count({b}) < len({b})"
            )]),
            DISTANCE_NULL_ERROR,
        ),
    ];
    let result = match name {
        "EUCLIDEAN_DISTANCE" => {
            let square = "(p[1] - p[2]) * (p[1] - p[2])";
            let result = format!(
                "sqrt({})",
                sum(&format!(
                    "list_transform(list_zip({a}, {b}), lambda p: {square})"
                ))
            );
            checks.push((
                Some(vec![
                    format!("NOT isfinite({result})"),
                    checked_sum(&format!(
                        "list_transform(list_zip({a}, {b}), lambda p: {})",
                        checked("p[1]", "p[2]", square)
                    )),
                ]),
                FLOAT_OVERFLOW_ERROR,
            ));
            result
        }
        _ => {
            let products = |x: &str, y: &str| {
                format!(
                    "list_transform(list_zip({x}, {y}), lambda p: {})",
                    "p[1] * p[2]"
                )
            };
            let checked_products = |x: &str, y: &str| {
                format!(
                    "list_transform(list_zip({x}, {y}), lambda p: {})",
                    checked("p[1]", "p[2]", "p[1] * p[2]")
                )
            };
            let (dot, length_a, length_b) = (
                sum(&products(a, b)),
                sum(&products(a, a)),
                sum(&products(b, b)),
            );
            let denominator = format!("(sqrt({length_a}) * sqrt({length_b}))");
            let result = format!("1 - {dot} / {denominator}");
            checks.push((Some(vec![format!("len({a}) = 0")]), DISTANCE_EMPTY_ERROR));
            checks.push((
                Some(vec![format!(
                    "NOT (isfinite({dot}) AND isfinite({length_a}) AND isfinite({length_b})) AND ({} OR {} OR {})",
                    checked_sum(&checked_products(a, b)),
                    checked_sum(&checked_products(a, a)),
                    checked_sum(&checked_products(b, b))
                )]),
                FLOAT_OVERFLOW_ERROR,
            ));
            checks.push((
                Some(vec![format!("{length_a} = 0 OR {length_b} = 0")]),
                DISTANCE_ZERO_ERROR,
            ));
            checks.push((
                Some(vec![format!(
                    "{denominator} < CAST('2.2250738585072014e-308' AS DOUBLE)"
                )]),
                DISTANCE_SCALE_ERROR,
            ));
            result
        }
    };
    let nulls = format!("{a} IS NULL OR {b} IS NULL");
    let result = guarded(checks, result, BigqueryType::Float64, false);
    Some(Ok(Emitted {
        sql: format!(
            "(CASE WHEN {nulls} THEN CAST(NULL AS DOUBLE) ELSE {} END)",
            result.sql
        ),
        ..result
    }))
}
