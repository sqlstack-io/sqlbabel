//! An expression's meaning together with the type PostgreSQL gives it.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{DecimalType, OnZero, Operator, WholeType};
use sqlbabel_tree::tree::main::numbers::read_decimal::read_decimal;
use sqlbabel_tree::tree::models::{DecimalConstant, Node, TypedColumn, Unread, Value};

use crate::expressions::_helpers::functions::absolute::{absolute, sign};
use crate::expressions::_helpers::functions::bucket;
use crate::expressions::_helpers::functions::count_bits::{as_bits, count_bits};
use crate::expressions::_helpers::functions::extreme;
use crate::expressions::_helpers::functions::gcd_lcm;
use crate::expressions::_helpers::functions::maths::maths;
use crate::expressions::_helpers::functions::power::power;
use crate::expressions::_helpers::functions::round::{is_plain, round};
use crate::expressions::_helpers::functions::square_root::{root_sign, square_root};
use crate::expressions::_helpers::functions::to_decimal;
use crate::expressions::_helpers::functions::whole_digits;
use crate::expressions::_helpers::operators::arithmetic::{arithmetic, negate};
use crate::expressions::_helpers::operators::divide::divide;
use crate::expressions::_helpers::operators::divide::divisor;
use crate::expressions::_helpers::operators::whole_divide::{asked, whole_divide};
use crate::expressions::_helpers::reading::names::column;
use crate::expressions::models::Kind;

pub(crate) fn typed(
    expression: &Expression,
    columns: &[TypedColumn],
) -> Result<(Node, Kind), Unread> {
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
    if let Some((of, left, right)) = gcd_lcm::asked(expression) {
        return gcd_lcm::gcd_lcm(of, typed(left, columns)?, typed(right, columns)?);
    }
    if let Some((value, result)) = to_decimal::asked(expression) {
        return to_decimal::to_decimal(typed(value, columns)?, result);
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
            if ["gamma", "lgamma", "erf", "erfc"]
                .iter()
                .any(|name| is_plain(call, name)) =>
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
        Expression::Function(call) if is_plain(call, "|/") => match call.args.as_slice() {
            [value] => root_sign(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call)
            if is_plain(call, "power") || is_plain(call, "pow") || is_plain(call, "dpow") =>
        {
            match call.args.as_slice() {
                [base, exponent] => power(typed(base, columns)?, typed(exponent, columns)?),
                _ => Err(Unread::Unsupported),
            }
        }
        Expression::Operator(sides) if matches!(sides.operator.as_deref(), Some(Expression::Identifier(name)) if name.name == "^") => {
            power(
                typed(&sides.this, columns)?,
                typed(&sides.expression, columns)?,
            )
        }
        Expression::Function(call) if is_plain(call, "bit_count") => {
            match call.args.first().and_then(as_bits) {
                Some((value, counted)) if call.args.len() == 1 => {
                    count_bits(typed(value, columns)?, counted)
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

fn number(literal: &Literal, sign: i64) -> Result<(Node, Kind), Unread> {
    match literal {
        Literal::Number(text) if text.contains(['.', 'e', 'E']) => decimal_number(text, sign),
        Literal::Number(text) => whole_number(text, sign),
        _ => Err(Unread::Unsupported),
    }
}

/// A number with a decimal point or an exponent, which keeps the decimals it is written with. PostgreSQL never takes it for floating point.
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
