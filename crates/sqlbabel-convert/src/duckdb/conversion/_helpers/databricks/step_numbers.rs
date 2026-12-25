//! How Databricks lowers the NUMBER steps, exactly at the result type Snowflake gives; `{left}`, `{right}` and `{guard.0}` stand for the operands and the zero-divisor message.
//!
//! Databricks keeps a sum exact and a product exact while its type fits 38 digits. Past that it drops scale, so a wide product, and every quotient, is computed on the operands' unscaled integers and rescaled by text.

use sqlbabel_blocks::steps::main::number_ties::number_ties;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::duckdb::conversion::_helpers::support::step_operands::number_result;
use crate::duckdb::conversion::models::DuckdbType;

/// The most digits a Databricks DECIMAL holds.
const DIGITS: u8 = 38;
/// The scale Databricks keeps, at least, when it narrows a product or quotient type past 38 digits.
const KEPT_SCALE: u8 = 6;
/// The most digits a dividend may have for a quotient Databricks types with that kept scale and still holds.
const DIVIDEND_DIGITS: u8 = 32;

/// A Databricks lowering of a NUMBER step, or one of its named mutations, which a proof must show give other results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NumberVariant {
    /// The lowering itself.
    Exact,
    /// The result one scale short, rounded there.
    ScaleOffByOne,
    /// The result one scale long.
    ScaleOneLong,
    /// The result negated.
    Negated,
    /// Half rounded to even, not away from zero.
    HalfEven,
    /// `-` for `+`, `+` for `-` and for `*`.
    SwappedSign,
    /// A zero divisor gives NULL instead of raising.
    UnguardedZero,
}

/// Databricks's lowering of NUMBER step `id` over `types`, or `None` when it has none for them.
pub(crate) fn number_step(id: &str, types: &[SnowflakeType]) -> Option<String> {
    number_lowering(id, types, NumberVariant::Exact)
}

/// The mutations of Databricks's lowering of NUMBER step `id` over `types`, each by name: those that change the result for these types. Half to even is one only where a tie of the operand types exists ([`number_ties`]).
pub(crate) fn number_mutations(id: &str, types: &[SnowflakeType]) -> Vec<(&'static str, String)> {
    let ties = match number_result(id, types) {
        Some(DuckdbType::Decimal { scale, .. }) => !number_ties(id, types, scale).is_empty(),
        _ => false,
    };
    let variants: &[(&str, NumberVariant)] = match id {
        "snowflake.add" | "snowflake.subtract" => &[
            ("sign swapped", NumberVariant::SwappedSign),
            ("result negated", NumberVariant::Negated),
            ("result scale one short", NumberVariant::ScaleOffByOne),
            ("result scale one long", NumberVariant::ScaleOneLong),
        ],
        "snowflake.multiply" => &[
            ("sum for product", NumberVariant::SwappedSign),
            ("half rounded to even", NumberVariant::HalfEven),
            ("result negated", NumberVariant::Negated),
            ("result scale one short", NumberVariant::ScaleOffByOne),
            ("result scale one long", NumberVariant::ScaleOneLong),
        ],
        "snowflake.divide" => &[
            ("half rounded to even", NumberVariant::HalfEven),
            ("result negated", NumberVariant::Negated),
            ("result scale one short", NumberVariant::ScaleOffByOne),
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

/// Databricks's lowering of NUMBER step `id` over `types` as `variant` changes it.
pub(crate) fn number_lowering(
    id: &str,
    types: &[SnowflakeType],
    variant: NumberVariant,
) -> Option<String> {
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
    let target = match variant {
        NumberVariant::ScaleOffByOne if rs > 0 => (rp - 1, rs - 1),
        NumberVariant::ScaleOneLong if rs < DIGITS => ((rp + 1).min(DIGITS), rs + 1),
        NumberVariant::ScaleOffByOne | NumberVariant::ScaleOneLong => return None,
        _ => (rp, rs),
    };
    match id {
        "snowflake.add" | "snowflake.subtract" => {
            let plus = id == "snowflake.add";
            let operator = match (plus, variant == NumberVariant::SwappedSign) {
                (true, false) | (false, true) => "+",
                _ => "-",
            };
            Some(cast(
                &format!("({{left}} {operator} {{right}})"),
                target,
                variant,
            ))
        }
        "snowflake.multiply" => {
            let product = match (variant, p1 + p2 < DIGITS || s1 + s2 <= KEPT_SCALE) {
                (NumberVariant::SwappedSign, _) => "({left} + {right})".to_owned(),
                (_, true) => "({left} * {right})".to_owned(),
                (_, false) => scaled(
                    &format!("({} * {})", unscaled("{left}", p1), unscaled("{right}", p2)),
                    s1 + s2,
                ),
            };
            Some(cast(&product, target, variant))
        }
        "snowflake.divide" => divide((p1, s1), (p2, s2), target, rs, variant),
        _ => None,
    }
}

/// `sql` as DECIMAL(p,s): a Databricks cast rounds half away from zero; `HalfEven` rounds to even first and `Negated` negates.
fn cast(sql: &str, (precision, scale): (u8, u8), variant: NumberVariant) -> String {
    match variant {
        NumberVariant::HalfEven => {
            format!("CAST(BROUND({sql}, {scale}) AS DECIMAL({precision},{scale}))")
        }
        NumberVariant::Negated => format!("CAST(-({sql}) AS DECIMAL({precision},{scale}))"),
        _ => format!("CAST({sql} AS DECIMAL({precision},{scale}))"),
    }
}

/// The unscaled integer of a DECIMAL `sql` of `precision` digits: its digits without the point.
fn unscaled(sql: &str, precision: u8) -> String {
    format!("CAST(REPLACE(CAST({sql} AS STRING), '.', '') AS DECIMAL({precision},0))")
}

/// The integer `sql` read as a DECIMAL(38,`scale`) whose last `scale` digits are its fraction.
fn scaled(sql: &str, scale: u8) -> String {
    if scale == 0 {
        return format!("CAST({sql} AS DECIMAL({DIGITS},0))");
    }
    let width = u32::from(scale) + 1;
    let digits = format!(
        "LPAD(CAST(ABS({sql}) AS STRING), GREATEST(LENGTH(CAST(ABS({sql}) AS STRING)), {width}), '0')"
    );
    format!(
        "CAST(CONCAT(CASE WHEN {sql} < 0 THEN '-' ELSE '' END, LEFT({digits}, LENGTH({digits}) - {scale}), '.', RIGHT({digits}, {scale})) AS DECIMAL({DIGITS},{scale}))"
    )
}

/// `{left} / {right}` at result scale `rs` as `target`: the dividend's unscaled integer shifted to that scale, divided exactly by the divisor's, then rounded half away from zero on the remainder; a zero divisor raises. `None` when the shifted dividend passes the digits Databricks holds there.
fn divide(
    (p1, s1): (u8, u8),
    (p2, s2): (u8, u8),
    target: (u8, u8),
    rs: u8,
    variant: NumberVariant,
) -> Option<String> {
    let shift = (rs + s2).checked_sub(s1)?;
    let digits = p1 + shift;
    if digits > DIVIDEND_DIGITS {
        return None;
    }
    let dividend = match shift {
        0 => unscaled("{left}", p1),
        _ => format!(
            "CAST({} * CAST(1{} AS DECIMAL({},0)) AS DECIMAL({digits},0))",
            unscaled("{left}", p1),
            "0".repeat(usize::from(shift)),
            shift + 1
        ),
    };
    let divisor = unscaled("{right}", p2);
    let remainder = format!("({dividend} % {divisor})");
    let whole = format!("CAST((({dividend} - {remainder}) / {divisor}) AS DECIMAL({digits},0))");
    let away = format!(
        "CASE WHEN ({{left}} < 0) <> ({{right}} < 0) THEN {whole} - 1 ELSE {whole} + 1 END"
    );
    let rounded = match variant {
        NumberVariant::HalfEven => format!(
            "CASE WHEN 2 * ABS({remainder}) > ABS({divisor}) OR (2 * ABS({remainder}) = ABS({divisor}) AND {whole} % 2 <> 0) THEN {away} ELSE {whole} END"
        ),
        _ => {
            format!("CASE WHEN 2 * ABS({remainder}) >= ABS({divisor}) THEN {away} ELSE {whole} END")
        }
    };
    let quotient = cast(&scaled(&rounded, rs), target, variant);
    let zero = match variant {
        NumberVariant::UnguardedZero => "NULL".to_owned(),
        _ => format!(
            "CAST(RAISE_ERROR({{guard.0}}) AS DECIMAL({},{}))",
            target.0, target.1
        ),
    };
    Some(format!(
        "CASE WHEN {{left}} IS NULL OR {{right}} IS NULL THEN NULL WHEN {{right}} = 0 THEN {zero} ELSE {quotient} END"
    ))
}
