//! An expression's meaning together with the type BigQuery gives it.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{
    AtZero, BelowZero, DecimalType, MathsFunction, OnZero, Operator, PastRounding, PastType,
    WholeType,
};
use sqlbabel_tree::tree::main::failures::marked_beside_null::marked_beside_null;
use sqlbabel_tree::tree::main::numbers::read_decimal::read_decimal;
use sqlbabel_tree::tree::main::numbers::read_double::read_double;
use sqlbabel_tree::tree::main::shapes::are_measured_inside::are_measured_inside;
use sqlbabel_tree::tree::main::shapes::is_absolute_of_column::is_absolute_of_column;
use sqlbabel_tree::tree::main::shapes::is_plain_arithmetic::is_plain_arithmetic;
use sqlbabel_tree::tree::main::shapes::is_root_of_column::is_root_of_column;
use sqlbabel_tree::tree::models::{
    DecimalConstant, DoubleConstant, Node, TypedColumn, Unread, Value,
};

use crate::expressions::_helpers::functions::absolute::{absolute, safe_absolute, sign};
use crate::expressions::_helpers::functions::bucket;
use crate::expressions::_helpers::functions::count_bits::count_bits;
use crate::expressions::_helpers::functions::extreme;
use crate::expressions::_helpers::functions::float_check;
use crate::expressions::_helpers::functions::list_length;
use crate::expressions::_helpers::functions::maths::maths;
use crate::expressions::_helpers::functions::power::power;
use crate::expressions::_helpers::functions::round::{is_plain, round};
use crate::expressions::_helpers::functions::square_root::square_root;
use crate::expressions::_helpers::functions::to_decimal;
use crate::expressions::_helpers::functions::whole_digits;
use crate::expressions::_helpers::numbers::float::ieee_divide;
use crate::expressions::_helpers::operators::arithmetic::{arithmetic, negate};
use crate::expressions::_helpers::operators::divide::divide;
use crate::expressions::_helpers::operators::divide::{divisor, safe_function};
use crate::expressions::_helpers::operators::safe::{safe_arithmetic, safe_negate, safe_operator};
use crate::expressions::_helpers::operators::safe_prefix::{Prefixed, safe_prefix};
use crate::expressions::_helpers::operators::whole_divide::{
    asked, is_beside_divide, whole_divide,
};
use crate::expressions::_helpers::reading::names::column;
use crate::expressions::models::Kind;

pub(crate) fn typed(
    expression: &Expression,
    columns: &[TypedColumn],
) -> Result<(Node, Kind), Unread> {
    if let Some((prefixed, call)) = safe_prefix(expression) {
        return match (prefixed, asked(&call)) {
            (Prefixed::OnZero(on_zero), Some((asked, left, right))) => {
                let (left, right) = (typed(left, columns)?, typed(right, columns)?);
                if !are_measured_inside(&left.0, &right.0, is_absolute_of_column)
                    && !is_beside_divide(&left, &right)
                {
                    return Err(Unread::Unsupported);
                }
                let (node, kind) = whole_divide(asked, left, right, on_zero)?;
                Ok((marked_beside_null(node), kind))
            }
            (Prefixed::OnZero(_), None) => Err(Unread::Unsupported),
            (Prefixed::NullBelowZero, _) => {
                square_root(typed(only(&call)?, columns)?, BelowZero::Null)
            }
            (Prefixed::NullForLowest, _) => safe_absolute(typed(only(&call)?, columns)?),
            (Prefixed::NullCosecant, _) => {
                let value = typed(only(&call)?, columns)?;
                if !is_plain_arithmetic(&value.0) && !is_root_of_column(&value.0) {
                    return Err(Unread::Unsupported);
                }
                maths(MathsFunction::Cosecant(AtZero::Null), vec![value])
            }
            (Prefixed::NullPower, _) => match &call {
                Expression::Function(call) => match call.args.as_slice() {
                    [base, exponent] => {
                        let (base, exponent) = (typed(base, columns)?, typed(exponent, columns)?);
                        if !are_measured_inside(&base.0, &exponent.0, is_root_of_column) {
                            return Err(Unread::Unsupported);
                        }
                        let (node, kind) = power(base, exponent, true)?;
                        Ok((marked_beside_null(node), kind))
                    }
                    _ => Err(Unread::Unsupported),
                },
                _ => Err(Unread::Unsupported),
            },
            (Prefixed::NullWhenLarge, _) => match &call {
                Expression::Function(call) => round(call, columns, PastRounding::Null),
                _ => Err(Unread::Unsupported),
            },
            (Prefixed::Unchanged, _) => typed(&call, columns),
        };
    }
    if let Some((asked, left, right)) = asked(expression) {
        let (right, on_zero) = divisor(right, OnZero::Error);
        return whole_divide(
            asked,
            typed(left, columns)?,
            typed(right, columns)?,
            on_zero,
        );
    }
    if let Some((value, list)) = bucket::asked(expression) {
        return bucket::bucket(typed(value, columns)?, list);
    }
    if let Some((asked, arguments)) = extreme::asked(expression) {
        let sides = arguments
            .iter()
            .map(|argument| typed(argument, columns))
            .collect::<Result<Vec<_>, _>>()?;
        return extreme::extreme(asked, sides);
    }
    if let Some((is, value)) = float_check::asked(expression) {
        return float_check::float_check(is, typed(value, columns)?);
    }
    if let Some((text, sign)) = to_decimal::written(expression) {
        let (Node::Value(Value::Decimal(number)), Kind::DecimalNumber(kind)) =
            decimal_number(&text, sign)?
        else {
            return Err(Unread::Unsupported);
        };
        let number = Node::Value(Value::Decimal(number));
        return to_decimal::to_decimal((number, Kind::Decimal(kind)));
    }
    if let Some((of, list)) = list_length::asked(expression) {
        return list_length::list_length(of, typed(list, columns)?);
    }
    if let Some(value) = to_decimal::asked(expression) {
        return to_decimal::to_decimal(typed(value, columns)?);
    }
    if let Some(asked) = whole_digits::asked(expression) {
        let value = typed(asked.value, columns)?;
        return whole_digits::whole_digits(asked, value);
    }
    match expression {
        Expression::Paren(inner) => typed(&inner.this, columns),
        Expression::Column(name) if !name.join_mark => column(name, columns),
        Expression::Literal(literal) => number(literal, 1),
        Expression::Neg(inner) => match &inner.this {
            Expression::Literal(literal) => number(literal, -1),
            other => negate(typed(other, columns)?),
        },
        Expression::Pos(inner) => typed(&inner.this, columns),
        Expression::Add(sides) => between(Operator::Add, &sides.left, &sides.right, columns),
        Expression::Sub(sides) => between(Operator::Subtract, &sides.left, &sides.right, columns),
        Expression::Mul(sides) => between(Operator::Multiply, &sides.left, &sides.right, columns),
        Expression::Function(call) if is_plain(call, "ABS") => match call.args.as_slice() {
            [value] => absolute(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "SIGN") => match call.args.as_slice() {
            [value] => sign(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "SQRT") => match call.args.as_slice() {
            [value] => square_root(typed(value, columns)?, BelowZero::Error),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "SEC") => match call.args.as_slice() {
            [value] => maths(MathsFunction::Secant, vec![typed(value, columns)?]),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "CSC") => match call.args.as_slice() {
            [value] => maths(
                MathsFunction::Cosecant(AtZero::Error),
                vec![typed(value, columns)?],
            ),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "IEEE_DIVIDE") => match call.args.as_slice() {
            [left, right] => ieee_divide(typed(left, columns)?, typed(right, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "POWER") || is_plain(call, "POW") => {
            match call.args.as_slice() {
                [base, exponent] => power(typed(base, columns)?, typed(exponent, columns)?, false),
                _ => Err(Unread::Unsupported),
            }
        }
        Expression::Function(call) if is_plain(call, "bit_count") => match call.args.as_slice() {
            [value] => count_bits(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if safe_operator(call).is_some() => {
            match (safe_operator(call), call.args.as_slice()) {
                (Some(operator), [left, right]) => {
                    safe_arithmetic(operator, typed(left, columns)?, typed(right, columns)?)
                }
                _ => Err(Unread::Unsupported),
            }
        }
        Expression::Function(call) if is_plain(call, "SAFE_NEGATE") => match call.args.as_slice() {
            [value] => safe_negate(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Div(sides) => {
            let (right, on_zero) = divisor(&sides.right, OnZero::Error);
            divide(
                typed(&sides.left, columns)?,
                typed(right, columns)?,
                on_zero,
            )
        }
        Expression::Function(call) => match (safe_function(call), call.args.as_slice()) {
            (Some(on_zero), [left, right]) => {
                let (left, right) = (typed(left, columns)?, typed(right, columns)?);
                if !are_measured_inside(&left.0, &right.0, |side| {
                    is_root_of_column(side) || is_absolute_of_column(side)
                }) {
                    return Err(Unread::Unsupported);
                }
                let (node, kind) = divide(left, right, on_zero)?;
                Ok((marked_beside_null(node), kind))
            }
            _ => round(call, columns, PastRounding::Error),
        },
        _ => Err(Unread::Unsupported),
    }
}

/// The one argument of `call`.
fn only(call: &Expression) -> Result<&Expression, Unread> {
    match call {
        Expression::Function(call) => match call.args.as_slice() {
            [value] => Ok(value),
            _ => Err(Unread::Unsupported),
        },
        _ => Err(Unread::Unsupported),
    }
}

fn between(
    operator: Operator,
    left: &Expression,
    right: &Expression,
    columns: &[TypedColumn],
) -> Result<(Node, Kind), Unread> {
    arithmetic(
        operator,
        typed(left, columns)?,
        typed(right, columns)?,
        PastType::Error,
    )
}

fn number(literal: &Literal, sign: i64) -> Result<(Node, Kind), Unread> {
    match literal {
        Literal::Number(text) if text.contains(['e', 'E']) => float_number(text, sign),
        Literal::Number(text) if text.contains('.') => decimal_number(text, sign),
        Literal::Number(text) => whole_number(text, sign),
        _ => Err(Unread::Unsupported),
    }
}

/// A number with a decimal point, which is exact only beside a NUMERIC. `-0.0` is -0 beside floating point, which no exact number is, so it is not read.
fn decimal_number(text: &str, sign: i64) -> Result<(Node, Kind), Unread> {
    let constant = read_decimal(text)?;
    if constant.unscaled == 0 && sign < 0 {
        return Err(Unread::Unsupported);
    }
    let digits = constant.unscaled.to_string().len();
    let precision = u8::try_from(digits)
        .map_err(|_| Unread::Unsupported)?
        .max(constant.scale);
    let kind = Kind::DecimalNumber(DecimalType {
        precision,
        scale: constant.scale,
    });
    let value = Value::Decimal(DecimalConstant {
        unscaled: constant.unscaled * i128::from(sign),
        scale: constant.scale,
    });
    Ok((Node::Value(value), kind))
}

fn whole_number(text: &str, sign: i64) -> Result<(Node, Kind), Unread> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Unread::Unsupported);
    }
    let number: i64 = text.parse().map_err(|_| Unread::Unsupported)?;
    let digits = u8::try_from(number.to_string().len()).map_err(|_| Unread::Unsupported)?;
    let kind = WholeType {
        bits: 64,
        signed: true,
    };
    Ok((
        Node::Value(Value::Integer(number * sign)),
        Kind::WholeNumber(digits, kind),
    ))
}

/// A number with an exponent, which is floating point except beside a NUMERIC.
fn float_number(text: &str, sign: i64) -> Result<(Node, Kind), Unread> {
    let constant = read_double(text)?;
    let value = f64::from_bits(constant.bits);
    let bits = if sign < 0 { -value } else { value }.to_bits();
    Ok((
        Node::Value(Value::Double(DoubleConstant { bits })),
        Kind::DoubleNumber,
    ))
}
