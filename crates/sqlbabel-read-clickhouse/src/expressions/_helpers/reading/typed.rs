//! An expression's meaning together with the type ClickHouse gives it.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::functions::models::{Function, SetQuantifier};
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{
    AtPole, FloatWidth, MathsFunction, MinusOneAndBelow, OnZero, Operator, WholeType,
};
use sqlbabel_tree::tree::main::numbers::read_double::read_double;
use sqlbabel_tree::tree::models::{DoubleConstant, Node, TypedColumn, Unread, Value};

use crate::expressions::_helpers::functions::absolute::{absolute, sign};
use crate::expressions::_helpers::functions::count_bits::count_bits;
use crate::expressions::_helpers::functions::extreme;
use crate::expressions::_helpers::functions::float_check;
use crate::expressions::_helpers::functions::gcd_lcm;
use crate::expressions::_helpers::functions::list_length;
use crate::expressions::_helpers::functions::list_product;
use crate::expressions::_helpers::functions::maths::maths;
use crate::expressions::_helpers::functions::power::power;
use crate::expressions::_helpers::functions::round::round;
use crate::expressions::_helpers::functions::square_root::square_root;
use crate::expressions::_helpers::functions::to_decimal;
use crate::expressions::_helpers::functions::to_whole;
use crate::expressions::_helpers::functions::whole_digits;
use crate::expressions::_helpers::functions::whole_power::whole_power;
use crate::expressions::_helpers::numbers::float::{float_divide, if_not_finite};
use crate::expressions::_helpers::operators::arithmetic::{arithmetic, negate};
use crate::expressions::_helpers::operators::divide::{divide, divide_decimal};
use crate::expressions::_helpers::operators::multiply_decimal::multiply_decimal;
use crate::expressions::_helpers::operators::safe::divisor;
use crate::expressions::_helpers::operators::whole_divide::{Instead, asked, whole_divide};
use crate::expressions::_helpers::reading::names::column;
use crate::expressions::models::Kind;

/// The functions read here whose names ClickHouse takes in any letter case. It tells capitals from small letters in the others.
const IN_ANY_CASE: [&str; 32] = [
    "abs",
    "bin",
    "ceil",
    "ceiling",
    "floor",
    "greatest",
    "hex",
    "hypot",
    "least",
    "lower",
    "max2",
    "min2",
    "mod",
    "modOrNull",
    "normL1",
    "normL2",
    "normLinf",
    "nullIf",
    "pmod",
    "pmodOrNull",
    "positiveModulo",
    "positiveModuloOrNull",
    "positive_modulo",
    "positive_modulo_or_null",
    "pow",
    "power",
    "round",
    "sign",
    "sqrt",
    "trunc",
    "truncate",
    "upper",
];

pub(crate) fn typed(
    expression: &Expression,
    columns: &[TypedColumn],
) -> Result<(Node, Kind), Unread> {
    if let Some((asked, instead, [left, right])) = asked(expression) {
        let (right, on_zero) = match instead {
            Instead::Fails => divisor(right, OnZero::ErrorEvenIfDividendNull),
            Instead::Null => (right, OnZero::Null),
            Instead::Zero => (right, OnZero::Zero),
        };
        return whole_divide(
            (asked, instead),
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
    if let Some((pick, [left, right])) = extreme::asked_of_two(expression) {
        return extreme::of_two(pick, typed(left, columns)?, typed(right, columns)?);
    }
    if let Some([value, lowest, highest]) = extreme::asked_of_limits(expression) {
        return extreme::clamp([
            typed(value, columns)?,
            typed(lowest, columns)?,
            typed(highest, columns)?,
        ]);
    }
    if let Some((is, value)) = float_check::asked(expression) {
        return float_check::float_check(is, typed(value, columns)?);
    }
    if let Some((of, left, right)) = gcd_lcm::asked(expression) {
        return gcd_lcm::gcd_lcm(of, typed(left, columns)?, typed(right, columns)?);
    }
    if let Some(asked) = to_decimal::asked(expression) {
        let value = typed(asked.value, columns)?;
        return to_decimal::to_decimal(asked, value);
    }
    if let Some(asked) = whole_digits::asked(expression) {
        let value = typed(asked.value, columns)?;
        return whole_digits::whole_digits(asked, value);
    }
    if let Some(asked) = to_whole::asked(expression) {
        let value = typed(asked.value, columns)?;
        return to_whole::to_whole(asked, value);
    }
    if let Some((of, list)) = list_length::asked(expression) {
        return list_length::list_length(of, typed(list, columns)?);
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
        Expression::Function(call) if is_plain(call, "plus") => {
            two(Operator::Add, &call.args, columns)
        }
        Expression::Function(call) if is_plain(call, "minus") => {
            two(Operator::Subtract, &call.args, columns)
        }
        Expression::Function(call) if is_plain(call, "multiply") => {
            two(Operator::Multiply, &call.args, columns)
        }
        Expression::Function(call) if is_plain(call, "negate") => match call.args.as_slice() {
            [value] => negate(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "abs") => match call.args.as_slice() {
            [value] => absolute(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "sign") => match call.args.as_slice() {
            [value] => sign(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "sqrt") => match call.args.as_slice() {
            [value] => square_root(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "hypot") => match call.args.as_slice() {
            [left, right] => maths(
                MathsFunction::LongSide,
                vec![typed(left, columns)?, typed(right, columns)?],
            ),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "erf") => match call.args.as_slice() {
            [value] => maths(MathsFunction::ErrorFunction, vec![typed(value, columns)?]),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "erfc") => match call.args.as_slice() {
            [value] => maths(
                MathsFunction::ErrorFunctionRest,
                vec![typed(value, columns)?],
            ),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "tgamma") => match call.args.as_slice() {
            [value] => maths(
                MathsFunction::Gamma(AtPole::Float),
                vec![typed(value, columns)?],
            ),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "lgamma") => match call.args.as_slice() {
            [value] => maths(
                MathsFunction::LogGamma(AtPole::Float),
                vec![typed(value, columns)?],
            ),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "e") && call.args.is_empty() => Ok((
            Node::Value(Value::Double(read_double("2.718281828459045")?)),
            Kind::Float(FloatWidth::Double),
        )),
        Expression::Function(call) if is_plain(call, "log1p") => match call.args.as_slice() {
            [value] => maths(
                MathsFunction::LogOfOnePlus(MinusOneAndBelow::Float),
                vec![typed(value, columns)?],
            ),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "ifNotFinite") => match call.args.as_slice() {
            [value, other] => if_not_finite(typed(value, columns)?, typed(other, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "pow") || is_plain(call, "power") => {
            match call.args.as_slice() {
                [base, exponent] => power(typed(base, columns)?, typed(exponent, columns)?),
                _ => Err(Unread::Unsupported),
            }
        }
        Expression::Function(call) if is_plain(call, "exp2") => match call.args.as_slice() {
            [exponent] => maths(MathsFunction::PowerOfTwo, vec![typed(exponent, columns)?]),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "intExp2") => match call.args.as_slice() {
            [exponent] => whole_power(2, typed(exponent, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "intExp10") => match call.args.as_slice() {
            [exponent] => whole_power(10, typed(exponent, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "multiplyDecimal") => {
            match call.args.as_slice() {
                [left, right] => {
                    multiply_decimal(typed(left, columns)?, typed(right, columns)?, None)
                }
                [left, right, Expression::Literal(scale)] => multiply_decimal(
                    typed(left, columns)?,
                    typed(right, columns)?,
                    Some(decimals(scale)?),
                ),
                _ => Err(Unread::Unsupported),
            }
        }
        Expression::Function(call) if is_plain(call, "bitCount") => match call.args.as_slice() {
            [value] => count_bits(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Div(sides) => {
            let (right, on_zero) = divisor(&sides.right, OnZero::ErrorEvenIfDividendNull);
            divide(
                typed(&sides.left, columns)?,
                typed(right, columns)?,
                on_zero,
            )
        }
        Expression::Function(call) if is_plain(call, "divide") => match call.args.as_slice() {
            [left, right] => {
                let (right, on_zero) = divisor(right, OnZero::ErrorEvenIfDividendNull);
                divide(typed(left, columns)?, typed(right, columns)?, on_zero)
            }
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "divideOrNull") => {
            match call.args.as_slice() {
                [left, right] => {
                    let (left, right) = (typed(left, columns)?, typed(right, columns)?);
                    if matches!(left.1, Kind::Decimal(_)) || matches!(right.1, Kind::Decimal(_)) {
                        return Err(Unread::UnsupportedTypes);
                    }
                    float_divide(left, right, OnZero::Null)
                }
                _ => Err(Unread::Unsupported),
            }
        }
        Expression::Function(call) if is_plain(call, "divideDecimal") => {
            match call.args.as_slice() {
                [left, right] => {
                    let (right, on_zero) = divisor(right, OnZero::Error);
                    divide_decimal(typed(left, columns)?, typed(right, columns)?, None, on_zero)
                }
                [left, right, Expression::Literal(scale)] => {
                    let (right, on_zero) = divisor(right, OnZero::Error);
                    let scale = Some(decimals(scale)?);
                    divide_decimal(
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

/// Whether `call` is `name(...)` with nothing but arguments in it. ClickHouse tells upper case from lower.
pub(crate) fn is_plain(call: &Function, name: &str) -> bool {
    (call.name == name || IN_ANY_CASE.contains(&name) && call.name.eq_ignore_ascii_case(name))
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
    let Literal::Number(text) = literal else {
        return Err(Unread::Unsupported);
    };
    if text.contains(['.', 'e', 'E']) {
        return float_number(text, sign);
    }
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Unread::Unsupported);
    }
    let number: i64 = text.parse().map_err(|_| Unread::Unsupported)?;
    let digits = u8::try_from(number.to_string().len()).map_err(|_| Unread::Unsupported)?;
    let signed = sign < 0;
    let needed = i64::BITS - (number - i64::from(signed)).leading_zeros() + u32::from(signed);
    let bits = [8, 16, 32, 64]
        .into_iter()
        .find(|bits| needed <= u32::from(*bits))
        .ok_or(Unread::Unsupported)?;
    let kind = WholeType { bits, signed };
    Ok((
        Node::Value(Value::Integer(number * sign)),
        Kind::WholeNumber(digits, kind),
    ))
}

/// A number with a point or an exponent, which is floating point.
fn float_number(text: &str, sign: i64) -> Result<(Node, Kind), Unread> {
    let constant = read_double(text)?;
    let value = f64::from_bits(constant.bits);
    let bits = if sign < 0 { -value } else { value }.to_bits();
    Ok((
        Node::Value(Value::Double(DoubleConstant { bits })),
        Kind::Float(FloatWidth::Double),
    ))
}
