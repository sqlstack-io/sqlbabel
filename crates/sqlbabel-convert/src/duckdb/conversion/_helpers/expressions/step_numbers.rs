//! How BigQuery lowers the NUMBER steps exactly at Snowflake's result type, with `{left}`, `{right}` and `{guard.0}` for the operands and zero-divisor message. BigQuery holds a NUMBER as NUMERIC, so it lowers only steps whose operands and result fit NUMERIC; it computes on BIGNUMERIC, whose 38 places hold every product of two NUMERICs exactly.

use sqlbabel_blocks::steps::main::number_ties::number_ties;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::duckdb::conversion::_helpers::support::step_operands::number_result;
use crate::duckdb::conversion::constants::{NUMERIC_INTEGER_DIGITS, NUMERIC_SCALE};
use crate::duckdb::conversion::models::DuckdbType;

/// The most digits of a dividend shifted one place past the quotient's scale and by the divisor's, the reader's DuckDB lowering holds as HUGEINT; BIGNUMERIC holds 38 integer digits too.
const DIVIDEND_DIGITS: u8 = 38;

/// A BigQuery lowering of a NUMBER step, or one of its named mutations, which a proof must show give other results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NumberVariant {
    /// The lowering itself.
    Exact,
    /// The result one scale short, rounded there.
    ScaleOffByOne,
    /// The right operand dropped, the result the left alone.
    DroppedRight,
    /// The result negated.
    Negated,
    /// Half rounded to even, not away from zero.
    HalfEven,
    /// `-` for `+`, `+` for `-` and for `*`.
    SwappedSign,
    /// A zero divisor gives NULL instead of raising.
    UnguardedZero,
}

/// The step that casts a NUMBER to FLOAT.
const TO_FLOAT: &str = "snowflake.number_to_float";

/// BigQuery's lowering of NUMBER step `id` over `types`, or `None` when it has none for them.
pub(crate) fn number_step(id: &str, types: &[SnowflakeType]) -> Option<String> {
    if id == TO_FLOAT {
        return float_cast(types, "CAST({value} AS FLOAT64)");
    }
    number_lowering(id, types, NumberVariant::Exact)
}

/// `lowering` of `snowflake.number_to_float` for one NUMBER operand, `None` for other types.
fn float_cast(types: &[SnowflakeType], lowering: &str) -> Option<String> {
    matches!(*types, [SnowflakeType::Number { precision, scale }] if numeric((precision, scale)))
        .then(|| lowering.to_owned())
}

/// The mutations of BigQuery's lowering of NUMBER step `id` over `types`, each by name: those that change the result for these types. Half to even is one only where a tie of the operand types exists ([`number_ties`]).
pub(crate) fn number_mutations(id: &str, types: &[SnowflakeType]) -> Vec<(&'static str, String)> {
    if id == TO_FLOAT {
        return [
            (
                "one double too far",
                "CAST({value} AS FLOAT64) * (1 + POW(2, -52))",
            ),
            ("result negated", "-CAST({value} AS FLOAT64)"),
            ("NULL becomes zero", "COALESCE(CAST({value} AS FLOAT64), 0)"),
        ]
        .into_iter()
        .filter_map(|(name, lowering)| Some((name, float_cast(types, lowering)?)))
        .collect();
    }
    let ties = match number_result(id, types) {
        Some(DuckdbType::Decimal { scale, .. }) => !number_ties(id, types, scale).is_empty(),
        _ => false,
    };
    let variants: &[(&str, NumberVariant)] = match id {
        "snowflake.add" | "snowflake.subtract" => &[
            ("sign swapped", NumberVariant::SwappedSign),
            ("result negated", NumberVariant::Negated),
            ("result scale one short", NumberVariant::ScaleOffByOne),
            ("right operand dropped", NumberVariant::DroppedRight),
        ],
        "snowflake.multiply" => &[
            ("sum for product", NumberVariant::SwappedSign),
            ("half rounded to even", NumberVariant::HalfEven),
            ("result negated", NumberVariant::Negated),
            ("result scale one short", NumberVariant::ScaleOffByOne),
            ("right operand dropped", NumberVariant::DroppedRight),
        ],
        "snowflake.divide" => &[
            ("half rounded to even", NumberVariant::HalfEven),
            ("result negated", NumberVariant::Negated),
            ("right operand dropped", NumberVariant::DroppedRight),
            ("zero divisor unguarded", NumberVariant::UnguardedZero),
        ],
        _ => &[],
    };
    variants
        .iter()
        .filter(|(_, variant)| ties || *variant != NumberVariant::HalfEven)
        .filter_map(|(name, variant)| Some((*name, number_lowering(id, types, *variant)?)))
        .collect()
}

/// Whether NUMERIC holds every value of NUMBER(`precision`, `scale`).
fn numeric((precision, scale): (u8, u8)) -> bool {
    scale <= NUMERIC_SCALE && precision - scale <= NUMERIC_INTEGER_DIGITS
}

/// BigQuery's lowering of NUMBER step `id` over `types` as `variant` changes it.
fn number_lowering(id: &str, types: &[SnowflakeType], variant: NumberVariant) -> Option<String> {
    let DuckdbType::Decimal {
        precision: rp,
        scale: rs,
    } = number_result(id, types)?
    else {
        return None;
    };
    let [
        SnowflakeType::Number {
            precision: p1,
            scale: s1,
        },
        SnowflakeType::Number {
            precision: p2,
            scale: s2,
        },
    ] = *types
    else {
        return None;
    };
    if !numeric((p1, s1)) || !numeric((p2, s2)) || !numeric((rp, rs)) {
        return None;
    }
    let scale = match variant {
        NumberVariant::ScaleOffByOne if rs > 0 => rs - 1,
        NumberVariant::ScaleOffByOne => return None,
        _ => rs,
    };
    match id {
        "snowflake.add" | "snowflake.subtract" | "snowflake.multiply" => {
            let operator = match (id, variant == NumberVariant::SwappedSign) {
                ("snowflake.add", false) | ("snowflake.subtract" | "snowflake.multiply", true) => {
                    "+"
                }
                ("snowflake.subtract", false) => "-",
                _ => "*",
            };
            let value = match variant {
                NumberVariant::DroppedRight => "CAST({left} AS BIGNUMERIC)".to_owned(),
                _ => {
                    format!("CAST({{left}} AS BIGNUMERIC) {operator} CAST({{right}} AS BIGNUMERIC)")
                }
            };
            Some(rounded(&value, scale, variant))
        }
        "snowflake.divide" => divide((p1, s1, s2), scale, variant),
        _ => None,
    }
}

/// `sql` rounded to `scale` as NUMERIC: BigQuery's ROUND rounds half away from zero; `HalfEven` rounds to even and `Negated` negates.
fn rounded(sql: &str, scale: u8, variant: NumberVariant) -> String {
    match variant {
        NumberVariant::HalfEven => {
            format!("CAST(ROUND({sql}, {scale}, 'ROUND_HALF_EVEN') AS NUMERIC)")
        }
        NumberVariant::Negated => format!("CAST(-ROUND({sql}, {scale}) AS NUMERIC)"),
        _ => format!("CAST(ROUND({sql}, {scale}) AS NUMERIC)"),
    }
}

/// `{left} / {right}` at `scale`: the dividend's unscaled integer shifted to that scale, divided exactly by the divisor's with the remainder from MOD, then rounded half away from zero on the remainder; a zero divisor raises. `None` when the dividend so shifted, and one place more, passes the digits the reader's DuckDB lowering holds.
fn divide((p1, s1, s2): (u8, u8, u8), scale: u8, variant: NumberVariant) -> Option<String> {
    if p1 - s1 + scale + s2 + 1 > DIVIDEND_DIGITS {
        return None;
    }
    let dividend = format!(
        "(CAST({{left}} AS BIGNUMERIC) * BIGNUMERIC '1{}')",
        "0".repeat(usize::from(scale + s2))
    );
    let divisor = format!(
        "(CAST({{right}} AS BIGNUMERIC) * BIGNUMERIC '1{}')",
        "0".repeat(usize::from(s2))
    );
    let remainder = format!("MOD({dividend}, {divisor})");
    let whole = format!("(({dividend} - {remainder}) / {divisor})");
    let away = format!("({whole} + SIGN({{left}}) * SIGN({{right}}))");
    let half = match variant {
        NumberVariant::HalfEven => format!(
            "2 * ABS({remainder}) > ABS({divisor}) OR (2 * ABS({remainder}) = ABS({divisor}) AND MOD({whole}, 2) <> 0)"
        ),
        _ => format!("2 * ABS({remainder}) >= ABS({divisor})"),
    };
    let sign = match variant {
        NumberVariant::Negated => "-",
        _ => "",
    };
    let quotient = match variant {
        NumberVariant::DroppedRight => rounded("CAST({left} AS BIGNUMERIC)", scale, variant),
        _ => format!(
            "CAST({sign}IF({half}, {away}, {whole}) / BIGNUMERIC '1{}' AS NUMERIC)",
            "0".repeat(usize::from(scale))
        ),
    };
    let zero = match variant {
        NumberVariant::UnguardedZero => "NULL",
        _ => "ERROR({guard.0})",
    };
    Some(format!(
        "CASE WHEN {{left}} IS NULL OR {{right}} IS NULL THEN NULL WHEN {{right}} = 0 THEN {zero} ELSE {quotient} END"
    ))
}
