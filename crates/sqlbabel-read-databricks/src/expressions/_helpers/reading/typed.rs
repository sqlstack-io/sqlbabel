//! An expression's meaning together with the type Databricks gives it.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::functions::models::{Function, SetQuantifier};
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{
    AtZero, DecimalType, FloatWidth, MathsFunction, MinusOneAndBelow, OnZero, Operator, PastType,
    WholeType,
};
use sqlbabel_tree::tree::main::numbers::read_decimal::read_decimal;
use sqlbabel_tree::tree::main::numbers::read_double::read_double;
use sqlbabel_tree::tree::main::shapes::are_measured_inside::are_measured_inside;
use sqlbabel_tree::tree::main::shapes::is_absolute_of_column::is_absolute_of_column;
use sqlbabel_tree::tree::main::shapes::is_root_of_column::is_root_of_column;
use sqlbabel_tree::tree::models::{
    DecimalConstant, DoubleConstant, Node, TypedColumn, Unread, Value,
};

use crate::expressions::_helpers::functions::absolute::{absolute, sign};
use crate::expressions::_helpers::functions::count_bits::count_bits;
use crate::expressions::_helpers::functions::extreme;
use crate::expressions::_helpers::functions::float_check;
use crate::expressions::_helpers::functions::maths::maths;
use crate::expressions::_helpers::functions::power::power;
use crate::expressions::_helpers::functions::round::round;
use crate::expressions::_helpers::functions::square_root::square_root;
use crate::expressions::_helpers::functions::whole_digits;
use crate::expressions::_helpers::numbers::float::nanvl;
use crate::expressions::_helpers::operators::arithmetic::{arithmetic, negate};
use crate::expressions::_helpers::operators::divide::divide;
use crate::expressions::_helpers::operators::divide::{divisor, safe_function};
use crate::expressions::_helpers::operators::safe::{safe_arithmetic, safe_operator};
use crate::expressions::_helpers::operators::whole_divide::{
    asked, on_zero as own_on_zero, whole_divide,
};
use crate::expressions::_helpers::reading::names::column;
use crate::expressions::models::Kind;

pub(crate) fn typed(
    expression: &Expression,
    columns: &[TypedColumn],
) -> Result<(Node, Kind), Unread> {
    if let Some((asked, left, right)) = asked(expression) {
        let (right, on_zero) = divisor(right, own_on_zero(expression, OnZero::Error));
        return whole_divide(
            asked,
            typed(left, columns)?,
            typed(right, columns)?,
            on_zero,
        );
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
        Expression::Function(call) if is_plain(call, "negative") => match call.args.as_slice() {
            [value] => negate(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "positive") => match call.args.as_slice() {
            [value] => typed(value, columns),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "abs") => match call.args.as_slice() {
            [value] => absolute(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "sign") || is_plain(call, "signum") => {
            match call.args.as_slice() {
                [value] => sign(typed(value, columns)?),
                _ => Err(Unread::Unsupported),
            }
        }
        Expression::Function(call) if is_plain(call, "sqrt") => match call.args.as_slice() {
            [value] => square_root(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "power") || is_plain(call, "pow") => {
            match call.args.as_slice() {
                [base, exponent] => power(typed(base, columns)?, typed(exponent, columns)?),
                _ => Err(Unread::Unsupported),
            }
        }
        Expression::Function(call) if is_plain(call, "hypot") => match call.args.as_slice() {
            [left, right] => maths(
                MathsFunction::LongSide,
                vec![typed(left, columns)?, typed(right, columns)?],
            ),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "e") && call.args.is_empty() => Ok((
            Node::Value(Value::Double(read_double("2.718281828459045")?)),
            Kind::Float(FloatWidth::Double),
        )),
        Expression::Function(call) if is_plain(call, "log1p") => match call.args.as_slice() {
            [value] => maths(
                MathsFunction::LogOfOnePlus(MinusOneAndBelow::Null),
                vec![typed(value, columns)?],
            ),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "sec") => match call.args.as_slice() {
            [value] => maths(MathsFunction::Secant, vec![typed(value, columns)?]),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "csc") => match call.args.as_slice() {
            [value] => maths(
                MathsFunction::Cosecant(AtZero::Infinity),
                vec![typed(value, columns)?],
            ),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "nanvl") => match call.args.as_slice() {
            [value, other] => nanvl(typed(value, columns)?, typed(other, columns)?),
            _ => Err(Unread::Unsupported),
        },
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
                divide(left, right, on_zero)
            }
            _ => round(call, columns),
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

/// Whether `call` is `name(...)` with nothing but arguments in it.
pub(crate) fn is_plain(call: &Function, name: &str) -> bool {
    call.name.eq_ignore_ascii_case(name)
        && call.qualified_name.is_empty()
        && call.name_clause.is_none()
        && call.on_error.is_none()
        && call.set_quantifier == SetQuantifier::None
        && !call.use_bracket_syntax
        && !call.no_parens
        && !call.quoted
        && !call.export_state
        && !call.from_separator
}

fn number(literal: &Literal, sign: i64) -> Result<(Node, Kind), Unread> {
    match literal {
        Literal::Number(text) if text.contains(['e', 'E']) => float_number(text, sign),
        Literal::Number(text) if text.contains('.') => decimal_number(text, sign),
        Literal::Number(text) => whole_number(text, sign),
        _ => Err(Unread::Unsupported),
    }
}

/// A number with a decimal point, whose type keeps the zeros at its end but not the ones at its start.
fn decimal_number(text: &str, sign: i64) -> Result<(Node, Kind), Unread> {
    let constant = read_decimal(text)?;
    let digits = constant.unscaled.to_string().len();
    let precision = u8::try_from(digits)
        .map_err(|_| Unread::Unsupported)?
        .max(constant.scale);
    let kind = Kind::Decimal(DecimalType {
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
    let bits = if (i64::from(i32::MIN)..=i64::from(i32::MAX)).contains(&(number * sign)) {
        32
    } else {
        64
    };
    let kind = WholeType { bits, signed: true };
    Ok((
        Node::Value(Value::Integer(number * sign)),
        Kind::WholeNumber(digits, kind),
    ))
}

/// A number with an exponent, which is floating point.
fn float_number(text: &str, sign: i64) -> Result<(Node, Kind), Unread> {
    let constant = read_double(text)?;
    let value = f64::from_bits(constant.bits);
    let bits = if sign < 0 { -value } else { value }.to_bits();
    Ok((
        Node::Value(Value::Double(DoubleConstant { bits })),
        Kind::Float(FloatWidth::Double),
    ))
}
