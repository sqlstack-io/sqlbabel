//! `width_bucket` with an array of bounds.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{BucketNan, FloatWidth, NumberType, WholeType};
use sqlbabel_tree::tree::main::numbers::read_decimal::read_decimal;
use sqlbabel_tree::tree::main::numbers::read_double::read_double;
use sqlbabel_tree::tree::main::shapes::bucket_of_exact::bucket_of_exact;
use sqlbabel_tree::tree::main::shapes::bucket_of_float::bucket_of_float;
use sqlbabel_tree::tree::models::{DecimalConstant, DoubleConstant, Node, Unread, Value};

use crate::expressions::_helpers::functions::round::is_plain;
use crate::expressions::models::Kind;

/// The type of its answer.
const ANSWER: WholeType = WholeType {
    bits: 32,
    signed: true,
};

/// The number and the bounds, when `expression` is this function and the bounds are written out.
pub(crate) fn asked(expression: &Expression) -> Option<(&Expression, &[Expression])> {
    let Expression::Function(call) = expression else {
        return None;
    };
    match call.args.as_slice() {
        [value, Expression::ArrayFunc(list)]
            if is_plain(call, "width_bucket") && !list.bracket_notation =>
        {
            Some((value, list.expressions.as_slice()))
        }
        _ => None,
    }
}

/// Exact numbers are compared exactly, and a 64-bit floating-point one in floating point, whatever the bounds are written as. NaN is the greatest number. A 32-bit one follows other rules and is not read. PostgreSQL takes bounds in any order, but its answer means nothing then, so those are not read either.
pub(crate) fn bucket(
    (value, kind): (Node, Kind),
    list: &[Expression],
) -> Result<(Node, Kind), Unread> {
    let number = match kind {
        Kind::Decimal(decimal) => NumberType::Decimal(decimal),
        Kind::Whole(whole) => NumberType::Whole(whole),
        Kind::Float(FloatWidth::Double) => {
            let bounds = list.iter().map(double).collect::<Result<Vec<_>, _>>()?;
            let node = bucket_of_float(value, BucketNan::Last, bounds, ANSWER)?;
            return Ok((node, Kind::Whole(ANSWER)));
        }
        Kind::Float(FloatWidth::Single) | Kind::WholeNumber(..) | Kind::Other => {
            return Err(Unread::UnsupportedTypes);
        }
    };
    let bounds = list.iter().map(exact).collect::<Result<Vec<_>, _>>()?;
    let node = bucket_of_exact((value, number), bounds, ANSWER)?;
    Ok((node, Kind::Whole(ANSWER)))
}

/// The digits of a written number, and whether a minus sign is before it.
fn written(bound: &Expression) -> Result<(&str, bool), Unread> {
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

fn exact(bound: &Expression) -> Result<Value, Unread> {
    let (text, below_zero) = written(bound)?;
    let sign = if below_zero { -1 } else { 1 };
    if let Ok(number) = text.parse::<i64>() {
        return Ok(Value::Integer(number * sign));
    }
    let is_whole = text.bytes().all(|byte| byte.is_ascii_digit());
    let number = if is_whole {
        read_decimal(&format!("{text}."))?
    } else {
        read_decimal(text)?
    };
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
