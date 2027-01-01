//! `RANGE_BUCKET`.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_syntax::expressions::types::models::DataType;
use sqlbabel_tree::operations::models::{BucketNan, FloatWidth, NumberType, WholeType};
use sqlbabel_tree::tree::main::numbers::read_decimal::read_decimal;
use sqlbabel_tree::tree::main::numbers::read_double::read_double;
use sqlbabel_tree::tree::main::shapes::bucket_of_exact::bucket_of_exact;
use sqlbabel_tree::tree::main::shapes::bucket_of_float::bucket_of_float;
use sqlbabel_tree::tree::models::{DecimalConstant, DoubleConstant, Node, Unread, Value};

use crate::expressions::_helpers::functions::round::is_plain;
use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::_helpers::operators::divide::{NUMERIC, is_numeric};
use crate::expressions::models::Kind;

/// The type of its answer.
const ANSWER: WholeType = WholeType {
    bits: 64,
    signed: true,
};
/// What the parser calls a list in square brackets.
const LIST: &str = "ARRAY";
/// The type whose literals hold up to 38 decimals.
const BIGNUMERIC: &str = "BIGNUMERIC";

/// How a bound is written, which decides what the whole list is compared as.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Written {
    /// Only digits.
    Whole,
    /// With a point or an exponent.
    Float,
    /// `NUMERIC '1.5'`.
    Numeric,
    /// `BIGNUMERIC '1.5'`.
    BigNumeric,
}

/// The number and the bounds, when `expression` is this function and the bounds are written out.
pub(crate) fn asked(expression: &Expression) -> Option<(&Expression, &[Expression])> {
    let Expression::Function(call) = expression else {
        return None;
    };
    match call.args.as_slice() {
        [value, Expression::Function(list)]
            if is_plain(call, "RANGE_BUCKET") && list.name == LIST =>
        {
            Some((value, list.args.as_slice()))
        }
        _ => None,
    }
}

/// An INT64 is compared exactly, unless one bound has a point or an exponent: then all of it is floating point. A NUMERIC takes only bounds written as `NUMERIC` or `BIGNUMERIC`, a BIGNUMERIC only the second, and floating point only a list with a point or an exponent. NaN gives NULL.
pub(crate) fn bucket(
    (value, kind): (Node, Kind),
    list: &[Expression],
) -> Result<(Node, Kind), Unread> {
    let forms = list.iter().map(form).collect::<Result<Vec<_>, _>>()?;
    let every = |wanted: Written| forms.iter().all(|form| *form == wanted);
    let decimals = every(Written::Numeric) || every(Written::BigNumeric);
    let floats = forms.contains(&Written::Float)
        && forms
            .iter()
            .all(|form| matches!(form, Written::Float | Written::Whole));
    let number = match kind {
        Kind::Whole(whole) if every(Written::Whole) || decimals => NumberType::Whole(whole),
        Kind::Decimal(decimal) if decimals && is_numeric(decimal) => NumberType::Decimal(decimal),
        Kind::Decimal(decimal) if every(Written::BigNumeric) => NumberType::Decimal(decimal),
        Kind::Whole(_) | Kind::Float(FloatWidth::Double) if floats => {
            let value = to_float(value, kind, FloatWidth::Double)?;
            let bounds = list.iter().map(double).collect::<Result<Vec<_>, _>>()?;
            let node = bucket_of_float(value, BucketNan::Null, bounds, ANSWER)?;
            return Ok((node, Kind::Whole(ANSWER)));
        }
        _ => return Err(Unread::UnsupportedTypes),
    };
    let bounds = list.iter().map(exact).collect::<Result<Vec<_>, _>>()?;
    let node = bucket_of_exact((value, number), bounds, ANSWER)?;
    Ok((node, Kind::Whole(ANSWER)))
}

fn form(bound: &Expression) -> Result<Written, Unread> {
    match bound {
        Expression::Cast(cast) => match &cast.to {
            DataType::Decimal {
                precision: None, ..
            } => Ok(Written::Numeric),
            DataType::Custom { name } if name == BIGNUMERIC => Ok(Written::BigNumeric),
            _ => Err(Unread::Unsupported),
        },
        _ => {
            let (text, _) = written(bound)?;
            Ok(if is_digits(text) {
                Written::Whole
            } else {
                Written::Float
            })
        }
    }
}

/// The digits of a written number, and whether a minus sign is before it. `NUMERIC '1.5'` is parsed as a cast that says its own type, which an ordinary cast does not.
fn written(bound: &Expression) -> Result<(&str, bool), Unread> {
    if let Expression::Cast(cast) = bound {
        return match &cast.this {
            Expression::Literal(literal) if cast.inferred_type.is_some() => {
                match literal.as_ref() {
                    Literal::String(text) => Ok(text
                        .strip_prefix('-')
                        .map_or((text.as_str(), false), |size| (size, true))),
                    _ => Err(Unread::Unsupported),
                }
            }
            _ => Err(Unread::Unsupported),
        };
    }
    let (literal, below_zero) = match bound {
        Expression::Neg(inner) => (&inner.this, true),
        other => (other, false),
    };
    match literal {
        Expression::Literal(literal) => match literal.as_ref() {
            Literal::Number(text) => Ok((text, below_zero)),
            _ => Err(Unread::Unsupported),
        },
        _ => Err(Unread::Unsupported),
    }
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn exact(bound: &Expression) -> Result<Value, Unread> {
    let (text, below_zero) = written(bound)?;
    let sign = if below_zero { -1 } else { 1 };
    if is_digits(text) {
        if let Ok(number) = text.parse::<i64>() {
            return Ok(Value::Integer(number * sign));
        }
        if form(bound)? == Written::Whole {
            return Err(Unread::Unsupported);
        }
    }
    let number = if is_digits(text) {
        read_decimal(&format!("{text}."))?
    } else {
        read_decimal(text)?
    };
    if form(bound)? == Written::Numeric && number.scale > NUMERIC.scale {
        return Err(Unread::Unsupported);
    }
    Ok(Value::Decimal(DecimalConstant {
        unscaled: number.unscaled * i128::from(sign),
        scale: number.scale,
    }))
}

fn double(bound: &Expression) -> Result<Value, Unread> {
    let (text, below_zero) = written(bound)?;
    let size = f64::from_bits(read_double(text)?.bits);
    let number = if below_zero { -size } else { size };
    Ok(Value::Double(DoubleConstant {
        bits: number.to_bits(),
    }))
}
