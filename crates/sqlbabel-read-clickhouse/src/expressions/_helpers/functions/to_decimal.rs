//! A cast of an exact number to a decimal of more than 38 digits.

use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_syntax::expressions::types::models::ClickHouseTypeArgument;
use sqlbabel_syntax::{DataType, Expression};
use sqlbabel_tree::operations::models::{CastNull, DecimalType, NumberType, Rounding};
use sqlbabel_tree::tree::main::to_decimal;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// The most digits that 128 bits hold.
const SHORT: u8 = 38;
/// The most digits that 256 bits hold.
const LONG: u8 = 76;
/// The most bits of a whole number that `CAST` takes.
const LARGEST_CAST: u16 = 64;

/// What a cast asks for, and of which value.
#[derive(Clone, Copy)]
pub(crate) struct Asked<'a> {
    result: DecimalType,
    null: CastNull,
    /// The most bits of a whole number that it takes.
    most_bits: u16,
    /// What is cast.
    pub(crate) value: &'a Expression,
}

/// What `expression` asks for, if it is such a cast. With ClickHouse's default settings, a cast to a type that is not `Nullable` fails on NULL.
pub(crate) fn asked(expression: &Expression) -> Option<Asked<'_>> {
    if let Expression::Cast(cast) = expression {
        if cast.format.is_some() || cast.default.is_some() {
            return None;
        }
        let (result, null) = match &cast.to {
            DataType::Nullable { inner } => (plain_type(inner)?, CastNull::Null),
            DataType::Custom { name } => named_type(name)?,
            other => (plain_type(other)?, CastNull::Error),
        };
        return Some(Asked {
            result,
            null,
            most_bits: LARGEST_CAST,
            value: &cast.this,
        });
    }
    let Expression::Function(call) = expression else {
        return None;
    };
    let [value, Expression::Literal(second)] = call.args.as_slice() else {
        return None;
    };
    match second.as_ref() {
        Literal::Number(scale) if is_plain(call, "toDecimal256") => Some(Asked {
            result: long(LONG, number(scale)?)?,
            null: CastNull::Null,
            most_bits: u16::MAX,
            value,
        }),
        Literal::String(kind) => {
            let (result, null) = named_type(kind)?;
            let null = if is_plain(call, "accurateCast") {
                null
            } else if is_plain(call, "accurateCastOrNull") {
                CastNull::Null
            } else {
                return None;
            };
            Some(Asked {
                result,
                null,
                most_bits: LARGEST_CAST,
                value,
            })
        }
        _ => None,
    }
}

/// ClickHouse cuts off the decimals that do not fit. It keeps a number under each NULL, and one of 256 bits may not fit once it has more decimals, so that is not read.
pub(crate) fn to_decimal(
    asked: Asked<'_>,
    (node, kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let value = match kind {
        Kind::Whole(whole) | Kind::WholeNumber(_, whole) if whole.bits <= asked.most_bits => {
            NumberType::Whole(whole)
        }
        Kind::Decimal(decimal)
            if decimal.precision <= SHORT || asked.result.scale <= decimal.scale =>
        {
            NumberType::Decimal(decimal)
        }
        _ => return Err(Unread::UnsupportedTypes),
    };
    let node = to_decimal::to_decimal(
        (node, value),
        asked.result,
        Rounding::TowardZero,
        asked.null,
    )
    .ok_or(Unread::UnsupportedTypes)?;
    Ok((node, Kind::Decimal(asked.result)))
}

fn plain_type(kind: &DataType) -> Option<DecimalType> {
    let DataType::ClickHouse { clickhouse_type } = kind else {
        return None;
    };
    if !is_decimal(&clickhouse_type.name) || !clickhouse_type.words.is_empty() {
        return None;
    }
    let digits = clickhouse_type
        .arguments
        .as_ref()?
        .iter()
        .map(digits_of)
        .collect::<Option<Vec<_>>>()?;
    match digits.as_slice() {
        [precision] => long(*precision, 0),
        [precision, scale] => long(*precision, *scale),
        _ => None,
    }
}

fn digits_of(argument: &ClickHouseTypeArgument) -> Option<u8> {
    let ClickHouseTypeArgument::Value {
        value: Expression::Literal(literal),
    } = argument
    else {
        return None;
    };
    match literal.as_ref() {
        Literal::Number(text) => number(text),
        _ => None,
    }
}

/// A type written as text, alone or in `Nullable`.
fn named_type(text: &str) -> Option<(DecimalType, CastNull)> {
    let inner = text
        .strip_prefix("Nullable(")
        .and_then(|rest| rest.strip_suffix(')'));
    let null = if inner.is_some() {
        CastNull::Null
    } else {
        CastNull::Error
    };
    let (name, rest) = inner.unwrap_or(text).split_once('(')?;
    let digits = rest.strip_suffix(')')?;
    let (precision, scale) = digits.split_once(',').unwrap_or((digits, "0"));
    if !is_decimal(name) {
        return None;
    }
    let result = long(number(precision.trim())?, number(scale.trim())?)?;
    Some((result, null))
}

fn number(text: &str) -> Option<u8> {
    let Ok(number) = text.parse() else {
        return None;
    };
    Some(number)
}

/// ClickHouse takes this name in any case.
fn is_decimal(name: &str) -> bool {
    name.eq_ignore_ascii_case("Decimal")
}

/// The type, if it has more than 38 digits and ClickHouse has it.
fn long(precision: u8, scale: u8) -> Option<DecimalType> {
    (precision > SHORT && precision <= LONG && scale <= precision)
        .then_some(DecimalType { precision, scale })
}
