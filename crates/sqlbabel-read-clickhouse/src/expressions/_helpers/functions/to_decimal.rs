//! A cast of an exact number to a decimal of more than 38 digits.

use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_syntax::expressions::types::models::ClickHouseTypeArgument;
use sqlbabel_syntax::{DataType, Expression};
use sqlbabel_tree::operations::models::{CastNull, DecimalType, NumberType, Rounding};
use sqlbabel_tree::tree::main::numbers::to_decimal;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// The most digits that 128 bits hold.
const SHORT: u8 = 38;
/// The most digits of a decimal kept in 32, 64, 128 and 256 bits, and the most decimals that every number of so many bits can be given in 256.
const MOST_ADDED: [(u8, u8); 4] = [(9, 67), (18, 57), (38, 38), (76, 0)];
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

/// ClickHouse cuts off the decimals that do not fit. It keeps a number under each NULL, which can be any that its bits hold, and not only one of the type. A cast that fails on some of those is not read.
pub(crate) fn to_decimal(
    asked: Asked<'_>,
    (node, kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let value = match kind {
        Kind::Whole(whole) | Kind::WholeNumber(_, whole) if whole.bits <= asked.most_bits => {
            NumberType::Whole(whole)
        }
        Kind::Decimal(decimal) if has_room(decimal, asked.result) => NumberType::Decimal(decimal),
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

/// Whether 256 bits hold every number that the bits of `kind` do, with the decimals of `result`.
fn has_room(kind: DecimalType, result: DecimalType) -> bool {
    MOST_ADDED
        .into_iter()
        .find(|(digits, _)| kind.precision <= *digits)
        .is_some_and(|(_, most)| result.scale.saturating_sub(kind.scale) <= most)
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
