//! Rounding functions on a decimal.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::functions::models::{Function, SetQuantifier};
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::main::exact::exact_rounded::exact_rounded;
use sqlbabel_tree::operations::models::{DecimalType, Operation, PastRounding, Rounding};
use sqlbabel_tree::tree::main::failures::may_pass_digits::may_pass_digits;
use sqlbabel_tree::tree::models::{ColumnType, Node, TypedColumn, Unread};

use crate::expressions::_helpers::numbers::float::{float_round, float_round_decimals};
use crate::expressions::_helpers::reading::typed::typed;

/// The most digits a number holds.
const MAX_PRECISION: u8 = 38;
/// The most digits a rounding is read with.
const MOST_DIGITS: i8 = 38;
/// Each function and how it rounds.
const FUNCTIONS: [(&str, Rounding); 6] = [
    ("ROUND", Rounding::HalfAwayFromZero),
    ("FLOOR", Rounding::Down),
    ("CEIL", Rounding::Up),
    ("CEILING", Rounding::Up),
    ("TRUNC", Rounding::TowardZero),
    ("TRUNCATE", Rounding::TowardZero),
];

/// `ROUND` with a third argument says how it treats halves. Snowflake can turn a calculated number past 38 digits into one of the other sign when it rounds it, without an error, which the tree says. `TRUNC` does not.
pub(crate) fn round(
    call: &Function,
    columns: &[TypedColumn],
) -> Result<(Node, ColumnType), Unread> {
    let (_, rounding) = FUNCTIONS
        .into_iter()
        .find(|(name, _)| is_plain(call, name))
        .ok_or(Unread::Unsupported)?;
    let (value, digits, rounding) = match call.args.as_slice() {
        [value] => (value, 0, rounding),
        [value, digits] => (value, digits_of(digits)?, rounding),
        [value, digits, Expression::Literal(mode)] if rounding == Rounding::HalfAwayFromZero => {
            (value, digits_of(digits)?, halves(mode)?)
        }
        _ => return Err(Unread::Unsupported),
    };
    let (node, kind) = typed(value, columns)?;
    let decimal = match kind {
        ColumnType::Decimal(decimal) => decimal,
        ColumnType::Float(width) if digits == 0 && matches!(call.args.as_slice(), [_] | [_, _]) => {
            return float_round(node, width, rounding);
        }
        ColumnType::Float(width)
            if rounding == Rounding::HalfAwayFromZero && matches!(call.args.as_slice(), [_, _]) =>
        {
            return float_round_decimals(node, width, digits);
        }
        _ => return Err(Unread::UnsupportedTypes),
    };
    exact_rounded(decimal, digits, rounding).ok_or(Unread::Unsupported)?;
    let cuts = i16::from(digits) < i16::from(decimal.scale);
    let past = if cuts && may_pass_digits(&node, MAX_PRECISION) {
        past(decimal, digits, rounding)?
    } else {
        PastRounding::Error
    };
    let result = answer_type(decimal, digits);
    let node = Node::Operation {
        operation: Operation::Round {
            value: decimal,
            digits,
            rounding,
            result,
            past,
        },
        operands: vec![node],
    };
    Ok((node, ColumnType::Decimal(result)))
}

/// What rounding a number past 38 digits does. `TRUNC` is right, and so are `FLOOR` and `CEIL` of a number with decimals. Rounding a half away at the 38th digit to the even one fails even where the answer is 0, so that is not read.
fn past(value: DecimalType, digits: i8, rounding: Rounding) -> Result<PastRounding, Unread> {
    let cut = i16::from(value.scale) - i16::from(digits);
    match rounding {
        Rounding::TowardZero => Ok(PastRounding::Error),
        Rounding::Down | Rounding::Up if value.scale > 0 => Ok(PastRounding::Error),
        Rounding::HalfToEven if cut >= i16::from(MAX_PRECISION) => Err(Unread::UnsupportedTypes),
        _ => Ok(PastRounding::WrapsBeforeCut),
    }
}

/// One digit more than the value has, even when digits are only cut off, or the value's own type when none are.
fn answer_type(value: DecimalType, digits: i8) -> DecimalType {
    let kept = u8::try_from(digits).unwrap_or(0);
    if digits >= 0 && kept >= value.scale {
        return value;
    }
    DecimalType {
        precision: value.precision.saturating_add(1).min(MAX_PRECISION),
        scale: kept,
    }
}

fn halves(mode: &Literal) -> Result<Rounding, Unread> {
    match mode {
        Literal::String(name) if name.eq_ignore_ascii_case("HALF_TO_EVEN") => {
            Ok(Rounding::HalfToEven)
        }
        Literal::String(name) if name.eq_ignore_ascii_case("HALF_AWAY_FROM_ZERO") => {
            Ok(Rounding::HalfAwayFromZero)
        }
        _ => Err(Unread::Unsupported),
    }
}

/// A number of digits written in the query. Past 38 either way some warehouses fail.
fn digits_of(written: &Expression) -> Result<i8, Unread> {
    let (literal, sign) = match written {
        Expression::Literal(literal) => (literal, 1),
        Expression::Neg(inner) => match &inner.this {
            Expression::Literal(literal) => (literal, -1),
            _ => return Err(Unread::Unsupported),
        },
        _ => return Err(Unread::Unsupported),
    };
    let Literal::Number(text) = literal.as_ref() else {
        return Err(Unread::Unsupported);
    };
    match text.parse::<i8>() {
        Ok(digits) if (0..=MOST_DIGITS).contains(&digits) => Ok(digits * sign),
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
