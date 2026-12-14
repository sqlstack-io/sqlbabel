//! Model-free BigQuery ML transformations over ordinary columns and arrays.

use crate::bigquery::conversion::_helpers::support::guards::{guarded, typed};
use crate::bigquery::conversion::_helpers::support::tree::fresh;
use crate::bigquery::conversion::constants::DISTANCE_NULL_ERROR;
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// The scalers convert each input to FLOAT64 before computing the extrema, even above 2^53.
pub(crate) fn scale(name: &str, column: &Emitted) -> Option<Emitted> {
    if column.data_type != BigqueryType::Int64 {
        return None;
    }
    let x = format!("CAST({} AS DOUBLE)", column.sql);
    let (numerator, denominator) = match name {
        "MAX_ABS_SCALER" => (x.clone(), format!("max(abs({x})) OVER ()")),
        "MIN_MAX_SCALER" => {
            let minimum = format!("min({x}) OVER ()");
            (
                format!("({x} - {minimum})"),
                format!("(max({x}) OVER () - {minimum})"),
            )
        }
        _ => return None,
    };
    Some(typed(
        format!(
            "(CASE WHEN {x} IS NULL THEN NULL WHEN {denominator} = 0 THEN 0.0 ELSE {numerator} / {denominator} END)"
        ),
        BigqueryType::Float64,
    ))
}

/// Model-free transformations with literal options.
pub(crate) fn preprocess(name: &str, values: &[Emitted]) -> Option<Emitted> {
    match (name, values) {
        ("ML.LP_NORM" | "ML.NORMALIZER", [vector, degree])
            if vector.data_type == BigqueryType::ArrayInt64
                && degree.constant == Some(Constant::Int(1)) =>
        {
            let x = &vector.sql;
            // Round before taking the magnitude, then add from left to right.
            let norm = format!(
                "list_reduce(list_transform({x}, lambda v: abs(CAST(v AS DOUBLE))), lambda s, v: s + v, CAST(0 AS DOUBLE))"
            );
            let (sql, kind) = if name == "ML.LP_NORM" {
                (norm, BigqueryType::Float64)
            } else {
                // Bind the norm once per vector, outside the element loop.
                let divisor = fresh(&x.to_ascii_lowercase(), "divisor");
                (
                    format!(
                        "list_transform([{norm}], lambda {divisor}: list_transform({x}, lambda v: v / coalesce(nullif({divisor}, 0), 1)))[1]"
                    ),
                    BigqueryType::ArrayFloat64,
                )
            };
            Some(guarded(
                vec![(
                    Some(vec![format!("list_count({x}) < len({x})")]),
                    DISTANCE_NULL_ERROR,
                )],
                sql,
                kind,
                false,
            ))
        }
        ("ML.BUCKETIZE", [point, splits]) if point.data_type == BigqueryType::Int64 => {
            let Some(Constant::Array(items)) = &splits.constant else {
                return None;
            };
            let mut previous = None;
            for item in items {
                let Constant::Int(split) = item else {
                    return None;
                };
                let boundary = *split as f64;
                if previous.is_some_and(|prior| prior >= boundary) {
                    return None;
                }
                previous = Some(boundary);
            }
            if items.is_empty() {
                return None;
            }
            let x = &point.sql;
            let bins = &splits.sql;
            let split = fresh(&x.to_ascii_lowercase(), "boundary");
            Some(typed(
                format!(
                    "(CASE WHEN {x} IS NULL THEN NULL ELSE 'bin_' || CAST(1 + len(list_filter({bins}, lambda {split}: CAST({split} AS DOUBLE) <= CAST({x} AS DOUBLE))) AS VARCHAR) END)"
                ),
                BigqueryType::String,
            ))
        }
        ("ML.NGRAMS", [tokens, widths, options @ ..])
            if tokens.data_type == BigqueryType::ArrayString =>
        {
            let Some(Constant::Array(items)) = &widths.constant else {
                return None;
            };
            let [Constant::Int(n), Constant::Int(end)] = items.as_slice() else {
                return None;
            };
            if n != end || *n < 1 {
                return None;
            }
            let separator = match options {
                [] => "' '",
                [value] if matches!(value.constant, Some(Constant::Text(_))) => &value.sql,
                _ => return None,
            };
            let words = &tokens.sql;
            let pos = fresh(&words.to_ascii_lowercase(), "pos");
            let grams = format!(
                "list_transform(range(1, len({words}) - {n} + 2), lambda {pos}: array_to_string(list_slice({words}, {pos}, {pos} + ({n} - 1)), {separator}))"
            );
            Some(guarded(
                vec![(
                    Some(vec![format!("list_count({words}) < len({words})")]),
                    DISTANCE_NULL_ERROR,
                )],
                grams,
                BigqueryType::ArrayString,
                false,
            ))
        }
        _ => None,
    }
}
