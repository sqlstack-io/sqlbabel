//! How ClickHouse lowers the NUMBER steps exactly at Snowflake's result type, with `{left}`, `{right}` and `{guard.0}` for the operands and zero-divisor message.

use sqlbabel_blocks::steps::main::number_ties::number_ties;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::duckdb::conversion::_helpers::support::step_operands::number_result;
use crate::duckdb::conversion::models::DuckdbType;

/// The most digits a ClickHouse Decimal128 holds, which an exact sum of two NUMBERs never passes.
const SUM_DIGITS: u8 = 38;
/// The most digits a ClickHouse Decimal256 holds, where products and quotients are computed.
const WIDE_DIGITS: u8 = 76;
/// The most digits of a dividend shifted one place past the quotient's scale and by the divisor's, the reader's DuckDB lowering holds as HUGEINT.
const DIVIDEND_DIGITS: u8 = 38;

/// A ClickHouse lowering of a NUMBER step, or one of its named mutations, which a proof must show give other results.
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

/// ClickHouse's lowering of NUMBER step `id` over `types`, or `None` when it has none for them.
pub(crate) fn number_step(id: &str, types: &[SnowflakeType]) -> Option<String> {
    if id == TO_FLOAT {
        return float_cast(types, "toFloat64(toString({value}))");
    }
    number_lowering(id, types, NumberVariant::Exact)
}

/// `lowering` of `snowflake.number_to_float` for one NUMBER operand, `None` for other types.
fn float_cast(types: &[SnowflakeType], lowering: &str) -> Option<String> {
    matches!(types, [SnowflakeType::Number { .. }]).then(|| lowering.to_owned())
}

/// The mutations of ClickHouse's lowering of NUMBER step `id` over `types`, each by name: those that change the result for these types. Half to even is one only where a tie of the operand types exists ([`number_ties`]).
pub(crate) fn number_mutations(id: &str, types: &[SnowflakeType]) -> Vec<(&'static str, String)> {
    if id == TO_FLOAT {
        return [
            (
                "one double too far",
                "toFloat64(toString({value})) * (1 + pow(2, -52))",
            ),
            ("result negated", "-toFloat64(toString({value}))"),
            (
                "NULL becomes zero",
                "coalesce(toFloat64(toString({value})), 0.)",
            ),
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

/// ClickHouse's lowering of NUMBER step `id` over `types` as `variant` changes it.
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
        SnowflakeType::Number { scale: s2, .. },
    ] = *types
    else {
        return None;
    };
    let target = match variant {
        NumberVariant::ScaleOffByOne if rs > 0 => (rp - 1, rs - 1),
        NumberVariant::ScaleOffByOne => return None,
        _ => (rp, rs),
    };
    match id {
        "snowflake.add" | "snowflake.subtract" => {
            let plus = matches!(id, "snowflake.add");
            let operator = match (plus, variant == NumberVariant::SwappedSign) {
                (true, false) | (false, true) => "+",
                _ => "-",
            };
            let sum = match variant {
                NumberVariant::DroppedRight => decimal("{left}", SUM_DIGITS, s1),
                _ => format!(
                    "({} {operator} {})",
                    decimal("{left}", SUM_DIGITS, s1),
                    decimal("{right}", SUM_DIGITS, s2)
                ),
            };
            Some(rounded(&sum, target, variant))
        }
        "snowflake.multiply" => {
            let operator = match variant {
                NumberVariant::SwappedSign => "+",
                _ => "*",
            };
            let product = match variant {
                NumberVariant::DroppedRight => decimal("{left}", WIDE_DIGITS, s1),
                _ => format!(
                    "({} {operator} {})",
                    decimal("{left}", WIDE_DIGITS, s1),
                    decimal("{right}", WIDE_DIGITS, s2)
                ),
            };
            Some(rounded(&product, target, variant))
        }
        "snowflake.divide" => divide((p1, s1, s2), target, rs, variant),
        _ => None,
    }
}

/// `sql` as a Nullable Decimal of `precision` digits at `scale`, which scales it up exactly.
fn decimal(sql: &str, precision: u8, scale: u8) -> String {
    format!("CAST({sql} AS Nullable(Decimal({precision}, {scale})))")
}

/// `sql` rounded to `scale` and held as Decimal(`precision`, `scale`): ClickHouse rounds a Decimal half away from zero and its cast truncates, so the cast keeps the rounded value; `HalfEven` rounds to even and `Negated` negates.
fn rounded(sql: &str, (precision, scale): (u8, u8), variant: NumberVariant) -> String {
    let value = match variant {
        NumberVariant::HalfEven => format!("roundBankers({sql}, {scale})"),
        NumberVariant::Negated => format!("-round({sql}, {scale})"),
        _ => format!("round({sql}, {scale})"),
    };
    decimal(&value, precision, scale)
}

/// `{left} / {right}` at result scale `rs` as `target`: the dividend held at least one place past `rs`, and at no less than the divisor's scale as ClickHouse requires, so its truncating division leaves the digits that decide rounding half away from zero; then rounded to `rs`. A zero divisor raises. `None` when the dividend so shifted, and by the divisor's scale, passes the digits the reader's DuckDB lowering holds.
fn divide(
    (p1, s1, s2): (u8, u8, u8),
    target: (u8, u8),
    rs: u8,
    variant: NumberVariant,
) -> Option<String> {
    let kept = rs + 1;
    if p1 - s1 + kept + s2 > DIVIDEND_DIGITS {
        return None;
    }
    let quotient = match variant {
        NumberVariant::DroppedRight => decimal("{left}", WIDE_DIGITS, s1),
        _ => format!(
            "({} / {})",
            decimal("{left}", WIDE_DIGITS, kept.max(s2)),
            decimal("nullIf({right}, 0)", WIDE_DIGITS, s2)
        ),
    };
    let value = rounded(&quotient, target, variant);
    let zero = match variant {
        NumberVariant::UnguardedZero => "NULL".to_owned(),
        _ => decimal("throwIf(1, {guard.0})", target.0, target.1),
    };
    Some(format!(
        "multiIf({{left}} IS NULL OR {{right}} IS NULL, NULL, {{right}} = 0, {zero}, {value})"
    ))
}
