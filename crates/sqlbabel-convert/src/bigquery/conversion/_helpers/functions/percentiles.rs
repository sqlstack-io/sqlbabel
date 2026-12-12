//! PERCENTILE_CONT and PERCENTILE_DISC over a window, computed as ZetaSQL's percentile.cc does: the partition's non-NULL values sorted with NaN first, the index and the interpolation weights from the exact product of the row count and the literal percentile, and a FLOAT64 interpolation `left * left_weight + right * right_weight` in doubles. DuckDB's quantile functions interpolate otherwise, so the converted SQL writes the computation out.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::literals::float;
use crate::bigquery::conversion::_helpers::expressions::operators::may_be_nan;
use crate::bigquery::conversion::_helpers::support::guards::typed;
use crate::bigquery::conversion::_helpers::support::tree::outside_function;
use crate::bigquery::conversion::constants::{DOUBLE_ZERO, PERCENTILE_CONT_NAME};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// The most bits of a percentile's binary fraction the converted SQL computes with: the product's fraction must fit in 64 bits.
const MAX_FRACTION_BITS: u32 = 64;
/// Below this mantissa and up to this many fraction bits, BIGINT holds the product of any realistic row count.
const SMALL_MANTISSA: u64 = 1 << 20;
const SMALL_FRACTION_BITS: u32 = 62;

/// `PERCENTILE_CONT(value, p)` or `PERCENTILE_DISC(value, p)` `OVER window`, where `window` partitions only, as BigQuery requires, and `p` is a literal in [0, 1]. With `respect_nulls`, as ZetaSQL does, the NULLs count among the rows and sort first, and an interpolation from a NULL takes the value above it.
pub(crate) fn percentile(
    name: &str,
    values: &[Emitted],
    window: &str,
    respect_nulls: bool,
) -> Result<Emitted, Refusal> {
    let refuse = |why: String| Err(outside_function(name, why));
    let [value, p] = values else {
        return refuse(format!("{name} takes a value and a percentile"));
    };
    let p = match p.constant {
        Some(Constant::Float(p)) => p,
        Some(Constant::Int(p)) => p as f64,
        _ => {
            return refuse("no rule converts a percentile known only as the query runs".to_owned());
        }
    };
    if !(0.0..=1.0).contains(&p) {
        return refuse(format!(
            "BigQuery rejects the percentile {p}, outside [0, 1]"
        ));
    }
    let (mantissa, bits) = fraction(p);
    if bits > MAX_FRACTION_BITS {
        return refuse(format!(
            "no rule converts the percentile {p}, whose binary fraction has more than {MAX_FRACTION_BITS} bits"
        ));
    }
    let continuous = name == PERCENTILE_CONT_NAME;
    let (element, data_type) = match (continuous, value.data_type) {
        (true, BigqueryType::Float64) => (value.sql.clone(), BigqueryType::Float64),
        (true, BigqueryType::Int64) => (
            format!("CAST({} AS DOUBLE)", value.sql),
            BigqueryType::Float64,
        ),
        (
            false,
            kind @ (BigqueryType::Int64
            | BigqueryType::Float64
            | BigqueryType::Numeric
            | BigqueryType::String
            | BigqueryType::Bytes
            | BigqueryType::Bool
            | BigqueryType::Date
            | BigqueryType::Datetime
            | BigqueryType::Time
            | BigqueryType::Timestamp),
        ) => (value.sql.clone(), kind),
        (_, other) => return refuse(format!("no rule converts {name} of {}", other.name())),
    };
    let present = format!("list_filter(list({element}) OVER {window}, lambda v: v IS NOT NULL)");
    let sorted = match data_type == BigqueryType::Float64 && may_be_nan(value) {
        true => format!(
            "list_transform(list_sort(list_transform({present}, lambda v: CASE WHEN isnan(v) THEN NULL ELSE v END), 'ASC', 'NULLS FIRST'), lambda v: coalesce(v, CAST('NaN' AS DOUBLE)))"
        ),
        false => format!("list_sort({present})"),
    };
    let sorted = match respect_nulls {
        true => format!(
            "list_concat(list_filter(list({element}) OVER {window}, lambda v: v IS NULL), {sorted})"
        ),
        false => sorted,
    };
    let rows = match continuous {
        true => "(len(s) - 1)",
        false => "len(s)",
    };
    let small = mantissa < SMALL_MANTISSA && bits <= SMALL_FRACTION_BITS;
    let position = |index: String| match small {
        true => index,
        false => format!("CAST({index} AS BIGINT)"),
    };
    let product = match (small, mantissa) {
        (true, 1) => rows.to_owned(),
        (true, _) => format!("({rows} * {mantissa})"),
        (false, _) => format!("(CAST({rows} AS HUGEINT) * {mantissa})"),
    };
    let mask = (1u128 << bits) - 1;
    let picked = match (continuous, bits) {
        (_, 0) if mantissa == 0 => "s[1]".to_owned(),
        (_, 0) => "s[len(s)]".to_owned(),
        (false, _) => format!(
            "s[{} + 1]",
            position(format!("greatest((({product} + {mask}) >> {bits}) - 1, 0)"))
        ),
        (true, _) => {
            let index = position(format!("({product} >> {bits})"));
            let fraction = format!("({product} & {mask})");
            let scale = float(2f64.powi(-i32::try_from(bits).unwrap_or(0))).sql;
            let low = format!("CAST(CAST({fraction} AS UBIGINT) AS DOUBLE) * {scale}");
            let (left, right) = match bits <= f64::MANTISSA_DIGITS {
                true => (format!("(1 - {low})"), format!("({low})")),
                false => {
                    let high = format!(
                        "CAST(CAST({} - {fraction} AS UBIGINT) AS DOUBLE) * {scale}",
                        mask + 1
                    );
                    let over = format!("{fraction} > {}", 1u128 << (bits - 1));
                    (
                        format!("(CASE WHEN {over} THEN {high} ELSE 1 - {low} END)"),
                        format!("(CASE WHEN {over} THEN 1 - {high} ELSE {low} END)"),
                    )
                }
            };
            let below_null = match respect_nulls {
                true => format!(" WHEN s[{index} + 1] IS NULL THEN s[{index} + 2]"),
                false => String::new(),
            };
            format!(
                "CASE WHEN {fraction} = 0 THEN s[{index} + 1]{below_null} ELSE s[{index} + 1] * {left} + s[{index} + 2] * {right} END"
            )
        }
    };
    Ok(typed(
        format!(
            "list_transform([{sorted}], lambda s: CASE WHEN len(s) = 0 THEN NULL ELSE {picked} END)[1]"
        ),
        data_type,
    ))
}

/// `p` as `mantissa * 2^-bits` with the mantissa odd, or 0 and 0 bits for zero.
fn fraction(p: f64) -> (u64, u32) {
    if p == DOUBLE_ZERO {
        return (0, 0);
    }
    let raw = p.to_bits();
    let biased = (raw >> 52) & 0x7ff;
    let (mut mantissa, mut exponent) = match biased {
        0 => (raw & ((1 << 52) - 1), -1074i32),
        _ => (
            (raw & ((1 << 52) - 1)) | (1 << 52),
            i32::try_from(biased).unwrap_or(0) - 1075,
        ),
    };
    while mantissa % 2 == 0 && exponent < 0 {
        mantissa /= 2;
        exponent += 1;
    }
    (mantissa, u32::try_from(-exponent).unwrap_or(0))
}
