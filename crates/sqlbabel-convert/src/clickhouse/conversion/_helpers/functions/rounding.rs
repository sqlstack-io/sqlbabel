//! Rounding: `floor`, `ceil`, `round`, `roundBankers` and `trunc` to a scale, and `roundToExp2`, `roundDuration` and `roundAge`.

use serde_json::Value;
use sqlbabel_blocks::steps::models::{ArrayStep, ElementKind, ScalarOperand};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::conversions::same_value;
use crate::clickhouse::conversion::_helpers::expressions::dispatch::{constructor, expression};
use crate::clickhouse::conversion::_helpers::expressions::operators::nothing;
use crate::clickhouse::conversion::_helpers::functions::numbers::{exactly, integral, may_be_nan};
use crate::clickhouse::conversion::_helpers::support::integers::{integer_literal, range_of};
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{
    field, list, node_kind, outside_function, understood,
};
use crate::clickhouse::conversion::_helpers::support::typing::parsed_type;
use crate::clickhouse::conversion::constants::{
    AGE_BUCKETS, DURATION_BUCKETS, MAX_SCALE_DIGITS, ROUNDING_RULE, SATURATED_SCALE,
};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted, Literal};

/// A physical integer column with a nonempty constant numeric array.
pub(crate) fn round_down(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let wrong = || {
        outside_function(
            "roundDown",
            "expected an integer column and finite literal boundaries".to_owned(),
        )
    };
    let [input, array] = args else {
        return Err(wrong());
    };
    let (Some(("column", _)), Some(("array", payload))) = (node_kind(input), node_kind(array))
    else {
        return Err(wrong());
    };
    let x = expression(input, site)?;
    let ClickHouseType::Integer { signed, bits } = x.data_type else {
        return Err(wrong());
    };
    let input = ScalarOperand {
        kind: ElementKind::Integer { signed, bits },
        nullable: x.nullable,
    };
    let mut items: Vec<Emitted> = Vec::new();
    for item in list(
        understood(payload, "array", &["expressions"])?,
        "expressions",
    ) {
        let literal = match node_kind(item) {
            Some(("neg", neg)) => field(understood(neg, "neg", &["this"])?, "this"),
            _ => item,
        };
        if !matches!(node_kind(literal), Some(("literal", _))) {
            return Err(wrong());
        }
        let value = expression(item, site)?;
        let finite = match value.literal {
            Some(Literal::Integer(n)) => (i128::from(i64::MIN)..=i128::from(u64::MAX)).contains(&n),
            Some(Literal::Float(bits)) => {
                f64::from_bits(bits).is_finite() && bits != (-0.0f64).to_bits()
            }
            _ => false,
        };
        if !finite {
            return Err(wrong());
        }
        items.push(value);
    }
    if items.is_empty() {
        return Err(wrong());
    }
    let bounds = constructor("array", &items, site)
        .map_err(|reason| outside_function("roundDown", reason))?;
    let ClickHouseType::Array {
        element, nullable, ..
    } = bounds.data_type
    else {
        return Err(wrong());
    };
    let kind = match parsed_type(element) {
        Some((ClickHouseType::Integer { signed, bits }, false)) => {
            ElementKind::Integer { signed, bits }
        }
        Some((ClickHouseType::Float64, false)) => ElementKind::Float64,
        _ => return Err(wrong()),
    };
    let (sql, output) = ArrayStep::round_down(
        (&x.sql, input),
        (&bounds.sql, ScalarOperand { kind, nullable }),
        site.log,
    )
    .ok_or_else(wrong)?;
    Ok(Emitted::typed(
        sql,
        parsed_type(output).ok_or_else(wrong)?.0,
        x.nullable,
    ))
}

/// Which way a value rounds to its scale.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rounding {
    /// `floor`: toward negative infinity.
    Floor,
    /// `ceil`: toward positive infinity.
    Ceil,
    /// `round`: a half to even for a float, away from zero for a decimal.
    Round,
    /// `roundBankers`: a half to even.
    Bankers,
    /// `trunc`: toward zero.
    Trunc,
}

/// A rounding function by name, `None` for a name no rule here converts.
pub(crate) fn rounding_call(
    name: &str,
    arguments: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let rounding = match name {
        "floor" => Rounding::Floor,
        "ceil" | "ceiling" => Rounding::Ceil,
        "round" => Rounding::Round,
        "roundBankers" => Rounding::Bankers,
        "trunc" | "truncate" => Rounding::Trunc,
        "roundToExp2" => return Some(round_to_exp2(name, arguments, site)),
        "roundDuration" => return Some(bucketed(name, arguments, (DURATION_BUCKETS, 16), site)),
        "roundAge" => return Some(bucketed(name, arguments, (AGE_BUCKETS, 8), site)),
        _ => return None,
    };
    Some(to_scale(name, rounding, arguments, site))
}

/// `f(x[, s])`: `x` rounded at `s` digits after the point, before it when negative, in the type of `x`.
fn to_scale(
    name: &str,
    rounding: Rounding,
    arguments: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let wrong = |reason: &str| outside_function(name, reason.to_owned());
    let (value, scale) = match arguments {
        [value] => (value, None),
        [value, scale] if integral(scale) => (value, Some(scale)),
        _ => return Err(wrong("no rule takes these arguments")),
    };
    let nullable = value.nullable || scale.is_some_and(|scale| scale.nullable);
    let constant = match scale {
        None => Some(0),
        Some(scale) => integer_literal(scale),
    };
    let _rule = site.log.rule(ROUNDING_RULE);
    match value.data_type {
        ClickHouseType::Nothing => Ok(nothing()),
        ClickHouseType::Float32 | ClickHouseType::Float64 => {
            float_to_scale(value, (scale, constant), rounding, nullable)
                .ok_or_else(|| wrong("no rule rounds a float to a scale outside 0 to 19 per row"))
        }
        ClickHouseType::Decimal {
            precision,
            scale: digits,
        } => {
            let Some(places) = constant else {
                return Err(wrong("no rule rounds a decimal to a scale per row"));
            };
            decimal_to_scale(value, (precision, digits), (places, rounding), nullable)
                .ok_or_else(|| wrong("no rule rounds this decimal to this scale in its type"))
        }
        _ if integral(value) => {
            let low = match (constant, scale) {
                (Some(places), _) => places,
                (None, Some(scale)) => range_of(scale).map_or(-1, |range| range.0),
                (None, None) => 0,
            };
            if low < 0 {
                return Err(wrong("no rule rounds an integer to tens or more"));
            }
            Ok(match (scale, constant) {
                (Some(scale), None) if scale.nullable => Emitted {
                    sql: format!("CASE WHEN {} IS NOT NULL THEN {} END", scale.sql, value.sql),
                    nullable: true,
                    ..value.clone()
                },
                _ => same_value(value.clone(), nullable),
            })
        }
        ref data_type => Err(wrong(&format!("no rule rounds {}", data_type.written()))),
    }
}

/// A float rounded as ClickHouse rounds it: scaled by 10^|s| in its own type, rounded, and scaled back; `None` for a per-row scale that may fall outside 0 to 19.
fn float_to_scale(
    value: &Emitted,
    (scale, constant): (Option<&Emitted>, Option<i128>),
    rounding: Rounding,
    nullable: bool,
) -> Option<Emitted> {
    let round = |sql: &str| match rounding {
        Rounding::Floor => format!("floor({sql})"),
        Rounding::Ceil => format!("ceil({sql})"),
        Rounding::Round | Rounding::Bankers => format!("round_even({sql}, 0)"),
        Rounding::Trunc => format!("trunc({sql})"),
    };
    let x = &value.sql;
    let sql = match (constant, scale) {
        (Some(0), _) => round(x),
        (Some(places), _) => {
            let factor = match places.unsigned_abs() > MAX_SCALE_DIGITS {
                true => SATURATED_SCALE.to_owned(),
                false => {
                    let Ok(exponent) = u32::try_from(places.unsigned_abs()) else {
                        return None;
                    };
                    10u128.pow(exponent).to_string()
                }
            };
            match places > 0 {
                true => format!("({} / {factor})", round(&format!("{x} * {factor}"))),
                false => format!("({} * {factor})", round(&format!("{x} / {factor}"))),
            }
        }
        (None, Some(scale)) => {
            let (low, high) = range_of(scale)?;
            if low < 0 || high > MAX_SCALE_DIGITS as i128 {
                return None;
            }
            let factor = format!(
                "CAST('1e' || {} AS {})",
                scale.sql,
                value.data_type.duckdb_name()
            );
            format!("({} / {factor})", round(&format!("{x} * {factor}")))
        }
        (None, None) => return None,
    };
    Some(Emitted::typed(sql, value.data_type.clone(), nullable))
}

/// A decimal rounded at `places` digits in its own type, `None` where DuckDB has no such rounding or the result may outgrow the type.
fn decimal_to_scale(
    value: &Emitted,
    (precision, digits): (u8, u8),
    (places, rounding): (i128, Rounding),
    nullable: bool,
) -> Option<Emitted> {
    if places >= i128::from(digits) {
        return Some(same_value(value.clone(), nullable));
    }
    let x = &value.sql;
    let rounded = match (rounding, places) {
        (_, ..0) => return None,
        (Rounding::Floor, 0) => format!("floor({x})"),
        (Rounding::Ceil, 0) => format!("ceil({x})"),
        (Rounding::Trunc, 0) => format!("trunc({x})"),
        (Rounding::Round, _) => format!("round({x}, {places})"),
        (Rounding::Bankers, _) => format!("round_even({x}, {places})"),
        _ => return None,
    };
    if rounding != Rounding::Trunc {
        let (low, high) = value.bounds?;
        let whole = 10i128.checked_pow(u32::from(precision - digits))?;
        if low.abs().max(high.abs()) + 1 >= whole {
            return None;
        }
    }
    Some(Emitted {
        bounds: value
            .bounds
            .map(|(low, high)| (low.min(0) - 1, high.max(0) + 1)),
        ..Emitted::typed(
            format!("CAST({rounded} AS {})", value.data_type.duckdb_name()),
            value.data_type.clone(),
            nullable,
        )
    })
}

/// `roundToExp2(x)` of an integer: the greatest power of two not above `x`, 0 below 1, in the type of `x`.
fn round_to_exp2(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = exactly(name, arguments)?;
    if value.data_type == ClickHouseType::Nothing {
        return Ok(nothing());
    }
    let high = match range_of(value) {
        Some(range) if integral(value) => range.1,
        _ => {
            return Err(outside_function(
                name,
                format!("no rule takes roundToExp2 of {}", value.data_type.written()),
            ));
        }
    };
    if high >= 1 << 31 {
        return Err(outside_function(
            name,
            "no rule finds the power of two of an integer of 2^31 or more".to_owned(),
        ));
    }
    let _rule = site.log.rule(ROUNDING_RULE);
    Ok(Emitted::typed(
        format!(
            "CASE WHEN {x} < 1 THEN 0 ELSE CAST(2 ** floor(log2({x})) AS {}) END",
            value.data_type.duckdb_name(),
            x = value.sql
        ),
        value.data_type.clone(),
        value.nullable,
    ))
}

/// `roundDuration(x)` and `roundAge(x)`: the value of the last of `buckets`, each a start and its value, that starts at or below `x`, 0 below the first, as an unsigned integer of `bits`. A NULL meets no test, so a `Nullable` value tests its last bucket where an ELSE would give a NULL that bucket.
fn bucketed(
    name: &str,
    arguments: &[Emitted],
    (buckets, bits): (&[(u16, u16)], u8),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [value] = exactly(name, arguments)?;
    if value.data_type == ClickHouseType::Nothing {
        return Ok(nothing());
    }
    if !(integral(value) || value.data_type.is_float()) || may_be_nan(value) {
        return Err(outside_function(
            name,
            format!("no rule takes {name} of {} here", value.data_type.written()),
        ));
    }
    let _rule = site.log.rule(ROUNDING_RULE);
    let result = ClickHouseType::integer(false, bits);
    let x = &value.sql;
    let (Some(first), Some(last)) = (buckets.first(), buckets.last()) else {
        return Err(outside_function(
            name,
            "no rule has these buckets".to_owned(),
        ));
    };
    let mut whens = vec![format!("WHEN {x} < {} THEN 0", first.0)];
    for pair in buckets.windows(2) {
        whens.push(format!("WHEN {x} < {} THEN {}", pair[1].0, pair[0].1));
    }
    whens.push(match value.nullable {
        true => format!("WHEN {x} >= {} THEN {}", last.0, last.1),
        false => format!("ELSE {}", last.1),
    });
    Ok(Emitted {
        bounds: Some((0, i128::from(last.1))),
        ..Emitted::typed(
            format!(
                "CAST(CASE {} END AS {})",
                whens.join(" "),
                result.duckdb_name()
            ),
            result,
            value.nullable,
        )
    })
}
