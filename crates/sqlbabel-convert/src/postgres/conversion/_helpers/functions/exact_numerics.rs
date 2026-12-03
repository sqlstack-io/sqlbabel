//! PostgreSQL's numeric division and square root at the scale it gives each value, for its `/`, average, variances and `sqrt`: the result rounded half away from zero at the digits PostgreSQL chooses, then held as a DuckDB DECIMAL(38, `HELD_SCALE`), whose wider scale pads each value with zeros. A value needing more digits after the point, or before it, raises rather than round again.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::postgres::conversion::_helpers::expressions::literals::{
    Decimal, quoted_text, typed_number,
};
use crate::postgres::conversion::constants::{
    DIVISION_ERROR, HELD_SCALE, MAX_DECIMAL_PRECISION, NEGATIVE_ROOT_ERROR,
    NUMERIC_DIGITS_DIVERGENCE,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// The digits of the fewest rows, and of the smallest unscaled value, past which a variance's integer sums could overflow 128 bits: below both, `count * squares` and `sum * sum` stay under 10 ^ 36, so the variance raises past them instead.
const VARIANCE_ROWS_DIGITS: u8 = 6;
/// See `VARIANCE_ROWS_DIGITS`.
pub(crate) const VARIANCE_VALUE_DIGITS: u8 = 12;

/// PostgreSQL's NUMERIC_MIN_SIG_DIGITS: the significant digits a quotient or root keeps at least.
const MIN_SIGNIFICANT_DIGITS: i64 = 16;
/// PostgreSQL's NUMERIC_MAX_DISPLAY_SCALE: the most digits after the point a quotient or root keeps.
const MAX_DISPLAY_SCALE: i64 = 1000;

/// The type every exact quotient and root is held at: plain `numeric` at `HELD_SCALE`, its values at scales of their own.
pub(crate) const HELD: PostgresType = PostgresType::Numeric {
    precision: MAX_DECIMAL_PRECISION,
    scale: HELD_SCALE,
    declared: false,
    uniform: false,
};

/// The exact aggregates of a group a variance reads: its count, and the sums of its unscaled values, of their squares below the bound, and of the largest unscaled magnitude, as DuckDB SQL.
pub(crate) struct Sums {
    pub(crate) count: String,
    pub(crate) sum: String,
    pub(crate) squares: String,
    pub(crate) largest: String,
}

/// DuckDB's raise of `message`, an Invalid Input Error as PostgreSQL's converted SQL raises.
fn raised(message: &str) -> String {
    format!("error({})", quoted_text(message))
}

/// The raise of a value whose scale exceeds the held scale or whose digits exceed 38.
fn too_wide() -> String {
    raised(&format!(
        "{NUMERIC_DIGITS_DIVERGENCE}: a numeric result needs more than {HELD_SCALE} digits after the point or {} before it",
        MAX_DECIMAL_PRECISION - HELD_SCALE
    ))
}

/// `10 ^ power` exactly, as a HUGEINT; DuckDB's `^` gives a DOUBLE.
pub(crate) fn ten(power: &str) -> String {
    match power.parse::<usize>() {
        Ok(power) if power <= usize::from(MAX_DECIMAL_PRECISION) => {
            format!("CAST(1{} AS HUGEINT)", "0".repeat(power))
        }
        _ => format!("CAST(rpad('1', CAST({power} + 1 AS INTEGER), '0') AS HUGEINT)"),
    }
}

/// `x * 10 ^ power` exactly, `x` a HUGEINT, raising where the product could pass 38 digits, which HUGEINT arithmetic would overflow.
fn shifted(x: &str, power: &str) -> String {
    format!(
        "list_transform([{x}], lambda pg_m: CASE WHEN length(CAST(abs(pg_m) AS VARCHAR)) + {power} > {MAX_DECIMAL_PRECISION} \
         THEN CAST({} AS HUGEINT) ELSE pg_m * {} END)[1]",
        too_wide(),
        ten(power)
    )
}

/// `n / d` of two HUGEINTs rounded half away from zero: `(|n| + |d| // 2) // |d|` with the quotient's sign, which no step overflows.
fn rounded_quotient(n: &str, d: &str) -> String {
    format!("((abs({n}) + abs({d}) // 2) // abs({d}) * sign({n}) * sign({d}))")
}

/// The exact value `x`, a whole number or a DECIMAL every value of which is at scale `scale`, unscaled as a HUGEINT: its digits without the point, which no multiplication can overflow.
pub(crate) fn unscaled(x: &str, scale: u8) -> String {
    match scale {
        0 => format!("CAST({x} AS HUGEINT)"),
        _ => format!(
            "CAST(replace(CAST(CAST({x} AS DECIMAL({MAX_DECIMAL_PRECISION}, {scale})) AS VARCHAR), '.', '') AS HUGEINT)"
        ),
    }
}

/// PostgreSQL's base-10000 weight and first base-10000 digit of the value `unscaled / 10 ^ scale`, both 0 for zero.
fn weight_and_first(unscaled: &str, scale: u8) -> (String, String) {
    let text = format!("CAST(abs({unscaled}) AS VARCHAR)");
    let exponent = format!("(length({text}) - 1 - {scale} + 400)");
    let width = format!("CAST({exponent} % 4 + 1 AS INTEGER)");
    (
        format!("(CASE WHEN {unscaled} = 0 THEN 0 ELSE {exponent} // 4 - 100 END)"),
        format!(
            "(CASE WHEN {unscaled} = 0 THEN 0 ELSE CAST(left(rpad({text}, {width}, '0'), {width}) AS INTEGER) END)"
        ),
    )
}

/// PostgreSQL's select_div_scale: the digits after the point it rounds `n / d` at, each held unscaled at its scale.
fn division_scale((n, n_scale): (&str, u8), (d, d_scale): (&str, u8)) -> String {
    let (n_weight, n_first) = weight_and_first(n, n_scale);
    let (d_weight, d_first) = weight_and_first(d, d_scale);
    format!(
        "least(greatest({MIN_SIGNIFICANT_DIGITS} - 4 * ({n_weight} - {d_weight} - CAST({n_first} <= {d_first} AS INTEGER)), {}), {MAX_DISPLAY_SCALE})",
        n_scale.max(d_scale)
    )
}

/// `unscaled`, a value held at `rscale` digits, as a DECIMAL(38, HELD_SCALE), raising where it needs more digits after the point or before it.
fn held(unscaled: &str, rscale: &str) -> String {
    let unit = format!("0.{}1", "0".repeat(usize::from(HELD_SCALE) - 1));
    format!(
        "list_transform([{unscaled}], lambda pg_u: CASE WHEN {rscale} > {HELD_SCALE} OR abs(pg_u) >= {} \
         THEN CAST({} AS DECIMAL({MAX_DECIMAL_PRECISION}, {HELD_SCALE})) \
         ELSE CAST(pg_u * {} AS DECIMAL({MAX_DECIMAL_PRECISION}, 0)) * CAST({unit} AS DECIMAL({MAX_DECIMAL_PRECISION}, {HELD_SCALE})) END)[1]",
        ten(&format!(
            "{} + {rscale}",
            MAX_DECIMAL_PRECISION - HELD_SCALE
        )),
        too_wide(),
        ten(&format!("{HELD_SCALE} - {rscale}"))
    )
}

/// PostgreSQL's numeric `n / d`, each held unscaled at its scale: the quotient rounded half away from zero at select_div_scale's digits, raising for a zero divisor; NULL where either is.
pub(crate) fn quotient((n, n_scale): (&str, u8), (d, d_scale): (&str, u8)) -> String {
    let rscale = division_scale(
        ("struct_extract(pg_div, 'n')", n_scale),
        ("struct_extract(pg_div, 'd')", d_scale),
    );
    let shifted = shifted(
        "struct_extract(pg_div, 'n')",
        &format!("pg_rscale + {d_scale} - {n_scale}"),
    );
    format!(
        "list_transform([{{'n': {n}, 'd': {d}}}], lambda pg_div: list_transform([{rscale}], lambda pg_rscale: \
         CASE WHEN struct_extract(pg_div, 'd') = 0 AND struct_extract(pg_div, 'n') IS NOT NULL \
         THEN CAST({} AS DECIMAL({MAX_DECIMAL_PRECISION}, {HELD_SCALE})) \
         ELSE {} END)[1])[1]",
        raised(DIVISION_ERROR),
        held(
            &rounded_quotient(&shifted, "struct_extract(pg_div, 'd')"),
            "pg_rscale"
        )
    )
}

/// The square root of `radicand`, at least 0 and held unscaled at `2 * rscale` digits, rounded half up at `rscale` digits and held: an integer square root from DuckDB's float estimate, one Newton step and one correction.
fn rounded_root(radicand: &str, rscale: &str) -> String {
    let estimate = "CAST(floor(sqrt(CAST(pg_v AS DOUBLE))) AS HUGEINT)";
    format!(
        "list_transform([{radicand}], lambda pg_v: list_transform([CASE WHEN pg_v = 0 THEN 0 ELSE ({estimate} + pg_v // {estimate}) // 2 END], lambda pg_s0: \
         list_transform([pg_s0 - CAST(pg_s0 * pg_s0 > pg_v AS INTEGER)], lambda pg_s: {})[1])[1])[1]",
        held(
            "(pg_s + CAST(pg_v - pg_s * pg_s > pg_s AS INTEGER))",
            rscale
        ),
    )
}

/// PostgreSQL's numeric `sqrt(x)` of `x` held unscaled at `scale`: rounded half up at the digits numeric_sqrt chooses from its weight, raising for a negative value; NULL for NULL.
pub(crate) fn root(x: &str, scale: u8) -> String {
    let (weight, _) = weight_and_first("pg_x", scale);
    let rscale = format!(
        "least(greatest({MIN_SIGNIFICANT_DIGITS} - (({weight} + 1) * 4 // 2 - 1), {scale}), {MAX_DISPLAY_SCALE})"
    );
    format!(
        "list_transform([{x}], lambda pg_x: list_transform([CAST({rscale} AS INTEGER)], lambda pg_rscale: \
         CASE WHEN pg_x < 0 THEN CAST({} AS DECIMAL({MAX_DECIMAL_PRECISION}, {HELD_SCALE})) ELSE {} END)[1])[1]",
        raised(&format!("{ARGUMENT_REJECTED}: {NEGATIVE_ROOT_ERROR}")),
        rounded_root(
            &shifted("pg_x", &format!("2 * pg_rscale - {scale}")),
            "pg_rscale"
        )
    )
}

/// PostgreSQL's numeric variance or standard deviation of a group of `count` values whose unscaled sum is `sum` and unscaled sum of squares `squares`, at scale `scale`: `(count * squares - sum * sum) / (count * (count - 1))`, or over `count * count` for the population, divided as numeric `/` is, and its root when `root`; 0 when the numerator is not positive, NULL below one value, or two for the sample; raising from a million rows or a value of 10 ^ 12 unscaled, whose sums could overflow.
pub(crate) fn variance(
    Sums {
        count,
        sum,
        squares,
        largest,
    }: &Sums,
    scale: u8,
    (sample, root_of): (bool, bool),
) -> String {
    let denominator = match sample {
        true => format!("CAST({count} AS HUGEINT) * ({count} - 1)"),
        false => format!("CAST({count} AS HUGEINT) * {count}"),
    };
    let numerator = format!("({count} * {squares} - {sum} * {sum})");
    let rscale = division_scale(
        ("struct_extract(pg_var, 'n')", scale * 2),
        ("struct_extract(pg_var, 'd')", 0),
    );
    let quotient = rounded_quotient(
        &shifted(
            "struct_extract(pg_var, 'n')",
            &format!("pg_rscale - {}", scale * 2),
        ),
        "struct_extract(pg_var, 'd')",
    );
    let value = match root_of {
        false => held(&quotient, "pg_rscale"),
        true => rounded_root(&shifted(&quotient, "pg_rscale"), "pg_rscale"),
    };
    let fewest = if sample { 2 } else { 1 };
    format!(
        "CASE WHEN {count} < {fewest} THEN NULL \
         WHEN {count} >= {} OR {largest} >= {} THEN CAST({} AS DECIMAL({MAX_DECIMAL_PRECISION}, {HELD_SCALE})) \
         ELSE list_transform([{{'n': {numerator}, 'd': {denominator}}}], lambda pg_var: \
         CASE WHEN struct_extract(pg_var, 'n') <= 0 THEN CAST(0 AS DECIMAL({MAX_DECIMAL_PRECISION}, {HELD_SCALE})) \
         ELSE list_transform([{rscale}], lambda pg_rscale: {value})[1] END)[1] END",
        ten(&VARIANCE_ROWS_DIGITS.to_string()),
        ten(&VARIANCE_VALUE_DIGITS.to_string()),
        too_wide(),
    )
}

/// A literal number of `value`'s type unscaled, with its scale; `None` for anything else.
fn literal_unscaled(value: &Emitted) -> Option<(i128, u8)> {
    let Some(Literal::Number(text)) = &value.literal else {
        return None;
    };
    let decimal = Decimal::parse(text)?;
    let scale = value.data_type.value_scale()?;
    if decimal.scale != usize::from(scale) {
        return None;
    }
    let Ok(digits) = decimal.digits.parse::<i128>() else {
        return None;
    };
    Some((if decimal.negative { -digits } else { digits }, scale))
}

/// [`weight_and_first`] of a literal: PostgreSQL's base-10000 weight and first base-10000 digit, both 0 for zero.
fn literal_weight_and_first(unscaled: i128, scale: u8) -> (i64, i64) {
    if unscaled == 0 {
        return (0, 0);
    }
    let magnitude = unscaled.unsigned_abs();
    let digits = magnitude.ilog10() + 1;
    let exponent = i64::from(digits) - 1 - i64::from(scale);
    let width = u32::try_from(exponent.rem_euclid(4) + 1).unwrap_or(1);
    let first = match digits.checked_sub(width) {
        Some(dropped) => magnitude / 10_u128.pow(dropped),
        None => magnitude * 10_u128.pow(width - digits),
    };
    let first = i64::try_from(first).unwrap_or_default();
    (exponent.div_euclid(4), first)
}

/// The unscaled value `unscaled` at `scale` digits as a literal `numeric` held at exactly that scale; `None` past 38 digits.
fn literal_numeric(unscaled: i128, scale: i64) -> Option<Emitted> {
    let Ok(scale) = usize::try_from(scale) else {
        return None;
    };
    let decimal = Decimal {
        negative: unscaled < 0,
        digits: unscaled.unsigned_abs().to_string(),
        scale,
    };
    let Ok(number) = typed_number(decimal, false) else {
        return None;
    };
    Some(number)
}

/// [`quotient`] of two literals, computed at convert time; `None` for a zero divisor, which the SQL raises for, and where the quotient needs more than 38 digits.
pub(crate) fn folded_quotient(left: &Emitted, right: &Emitted) -> Option<Emitted> {
    let ((n, n_scale), (d, d_scale)) = (literal_unscaled(left)?, literal_unscaled(right)?);
    if d == 0 {
        return None;
    }
    let (n_weight, n_first) = literal_weight_and_first(n, n_scale);
    let (d_weight, d_first) = literal_weight_and_first(d, d_scale);
    let rscale = (MIN_SIGNIFICANT_DIGITS
        - 4 * (n_weight - d_weight - i64::from(n_first <= d_first)))
    .max(i64::from(n_scale.max(d_scale)))
    .min(MAX_DISPLAY_SCALE);
    let Ok(shift) = u32::try_from(rscale + i64::from(d_scale) - i64::from(n_scale)) else {
        return None;
    };
    let shifted = n.checked_mul(10_i128.checked_pow(shift)?)?;
    let rounded = (shifted.abs().checked_mul(2)? + d.abs()) / d.abs().checked_mul(2)?;
    literal_numeric(rounded * shifted.signum() * d.signum(), rscale)
}

/// [`root`] of a literal, computed at convert time; `None` for a negative value, which the SQL raises for, and where the root needs more than 38 digits.
pub(crate) fn folded_root(value: &Emitted) -> Option<Emitted> {
    let (x, scale) = literal_unscaled(value)?;
    let (weight, _) = literal_weight_and_first(x, scale);
    let rscale = (MIN_SIGNIFICANT_DIGITS - (2 * (weight + 1) - 1))
        .max(i64::from(scale))
        .min(MAX_DISPLAY_SCALE);
    let Ok(shift) = u32::try_from(2 * rscale - i64::from(scale)) else {
        return None;
    };
    if x < 0 {
        return None;
    }
    let radicand = x.checked_mul(10_i128.checked_pow(shift)?)?;
    let floor = radicand.isqrt();
    literal_numeric(floor + i128::from(radicand - floor * floor > floor), rscale)
}
