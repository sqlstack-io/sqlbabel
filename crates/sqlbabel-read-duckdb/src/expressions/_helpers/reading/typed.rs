//! An expression's meaning together with the type DuckDB gives it.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::functions::models::{Function, SetQuantifier};
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{DecimalType, FloatWidth, OnZero, Operator};
use sqlbabel_tree::tree::main::numbers::read_decimal::read_decimal;
use sqlbabel_tree::tree::main::numbers::read_double::read_double;
use sqlbabel_tree::tree::models::{
    DecimalConstant, DoubleConstant, Node, TypedColumn, Unread, Value,
};

use crate::expressions::_helpers::functions::absolute::{absolute, sign};
use crate::expressions::_helpers::functions::any_failure;
use crate::expressions::_helpers::functions::count_bits::count_bits;
use crate::expressions::_helpers::functions::extreme;
use crate::expressions::_helpers::functions::float_check;
use crate::expressions::_helpers::functions::gcd_lcm;
use crate::expressions::_helpers::functions::list_product;
use crate::expressions::_helpers::functions::maths::maths;
use crate::expressions::_helpers::functions::power::power;
use crate::expressions::_helpers::functions::round::round;
use crate::expressions::_helpers::functions::square_root::square_root;
use crate::expressions::_helpers::functions::to_whole;
use crate::expressions::_helpers::functions::whole_digits;
use crate::expressions::_helpers::numbers::float::{float_divide, float_divide_down};
use crate::expressions::_helpers::operators::arithmetic::{arithmetic, negate};
use crate::expressions::_helpers::operators::divide::divide;
use crate::expressions::_helpers::operators::divide::divisor;
use crate::expressions::_helpers::operators::whole_divide::{asked, whole_divide};
use crate::expressions::_helpers::reading::names::column;
use crate::expressions::models::Kind;

/// The most digits a DuckDB decimal holds.
const MAX_PRECISION: u8 = 38;

pub(crate) fn typed(
    expression: &Expression,
    columns: &[TypedColumn],
) -> Result<(Node, Kind), Unread> {
    if let Some(value) = any_failure::asked(expression) {
        return any_failure::any_failure(typed(value, columns)?);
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
    if let Some((of, left, right)) = gcd_lcm::asked(expression) {
        return gcd_lcm::gcd_lcm(of, typed(left, columns)?, typed(right, columns)?);
    }
    if let Some(asked) = whole_digits::asked(expression) {
        let value = typed(asked.value, columns)?;
        return whole_digits::whole_digits(asked, value);
    }
    if let Some(asked) = to_whole::asked(expression) {
        let value = typed(asked.value, columns)?;
        return to_whole::to_whole(asked, value);
    }
    if let Some(list) = list_product::asked(expression) {
        return list_product::list_product(typed(list, columns)?);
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
        Expression::Function(call) if is_plain(call, "abs") || is_plain(call, "@") => {
            match call.args.as_slice() {
                [value] => absolute(typed(value, columns)?),
                _ => Err(Unread::Unsupported),
            }
        }
        Expression::Function(call) if is_plain(call, "sign") => match call.args.as_slice() {
            [value] => sign(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call)
            if ["gamma", "lgamma"].iter().any(|name| is_plain(call, name)) =>
        {
            match call.args.as_slice() {
                [value] => maths(&call.name, typed(value, columns)?),
                _ => Err(Unread::Unsupported),
            }
        }
        Expression::Function(call) if is_plain(call, "sqrt") => match call.args.as_slice() {
            [value] => square_root(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "pow") || is_plain(call, "power") => {
            match call.args.as_slice() {
                [base, exponent] => power(typed(base, columns)?, typed(exponent, columns)?),
                _ => Err(Unread::Unsupported),
            }
        }
        Expression::Operator(sides) if matches!(sides.operator.as_deref(), Some(Expression::Var(name)) if name.this == "^" || name.this == "**") => {
            power(
                typed(&sides.this, columns)?,
                typed(&sides.expression, columns)?,
            )
        }
        Expression::Function(call) if is_plain(call, "bit_count") => match call.args.as_slice() {
            [value] => count_bits(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Div(sides) => {
            let (right, on_zero) = divisor(&sides.right, OnZero::Error);
            float_divide(
                typed(&sides.left, columns)?,
                typed(right, columns)?,
                on_zero,
            )
        }
        Expression::Function(call) if is_plain(call, "fdiv") => match call.args.as_slice() {
            [left, right] => {
                let (right, on_zero) = divisor(right, OnZero::Error);
                float_divide_down(typed(left, columns)?, typed(right, columns)?, on_zero)
            }
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "add") => {
            two(Operator::Add, &call.args, columns)
        }
        Expression::Function(call) if is_plain(call, "subtract") => {
            two(Operator::Subtract, &call.args, columns)
        }
        Expression::Function(call) if is_plain(call, "multiply") => {
            two(Operator::Multiply, &call.args, columns)
        }
        Expression::Function(call) if is_plain(call, "decimal_division") => {
            match call.args.as_slice() {
                [left, right] => {
                    let (right, on_zero) = divisor(right, OnZero::Error);
                    divide(typed(left, columns)?, typed(right, columns)?, None, on_zero)
                }
                [left, right, Expression::Literal(scale)] => {
                    let (right, on_zero) = divisor(right, OnZero::Error);
                    let scale = Some(decimals(scale)?);
                    divide(
                        typed(left, columns)?,
                        typed(right, columns)?,
                        scale,
                        on_zero,
                    )
                }
                _ => Err(Unread::Unsupported),
            }
        }
        Expression::Function(call) => round(call, columns),
        _ => Err(Unread::Unsupported),
    }
}

fn between(
    operator: Operator,
    left: &Expression,
    right: &Expression,
    columns: &[TypedColumn],
) -> Result<(Node, Kind), Unread> {
    arithmetic(operator, typed(left, columns)?, typed(right, columns)?)
}

/// The same, written as a function.
fn two(
    operator: Operator,
    arguments: &[Expression],
    columns: &[TypedColumn],
) -> Result<(Node, Kind), Unread> {
    match arguments {
        [left, right] => between(operator, left, right, columns),
        _ => Err(Unread::Unsupported),
    }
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

fn decimals(literal: &Literal) -> Result<u8, Unread> {
    match literal {
        Literal::Number(text) => text.parse().map_err(|_| Unread::Unsupported),
        _ => Err(Unread::Unsupported),
    }
}

fn number(literal: &Literal, sign: i64) -> Result<(Node, Kind), Unread> {
    match literal {
        Literal::Number(text) if text.contains(['e', 'E']) => float_number(text, sign),
        Literal::Number(text) if text.contains('.') => decimal_number(text, sign),
        Literal::Number(text) => whole_number(text, sign),
        _ => Err(Unread::Unsupported),
    }
}

/// A number with a decimal point, whose type counts every digit written.
fn decimal_number(text: &str, sign: i64) -> Result<(Node, Kind), Unread> {
    let constant = read_decimal(text)?;
    let precision = u8::try_from(text.len() - 1).map_err(|_| Unread::Unsupported)?;
    if precision > MAX_PRECISION {
        return Err(Unread::Unsupported);
    }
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

/// A whole number, whose type depends on what is beside it.
fn whole_number(text: &str, sign: i64) -> Result<(Node, Kind), Unread> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Unread::Unsupported);
    }
    let number: i64 = text.parse().map_err(|_| Unread::Unsupported)?;
    Ok((
        Node::Value(Value::Integer(number * sign)),
        Kind::WholeNumber(number * sign),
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
