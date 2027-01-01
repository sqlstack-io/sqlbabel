//! `//`, `%` and `mod`.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{
    DecimalType, NumberType, OnZero, Operation, RemainderFails, RemainderSign,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::float_remainder;
use crate::expressions::_helpers::numbers::whole::{as_decimal, common_type, whole_sides};
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// The most digits a DuckDB decimal holds.
const MAX_PRECISION: u8 = 38;

/// Which of the two a query asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// The quotient, cut to a whole number.
    WholeDivide,
    /// What is left, with this sign.
    Remainder(RemainderSign),
}

/// What `expression` asks for, and its two sides.
pub(crate) fn asked(expression: &Expression) -> Option<(Asked, &Expression, &Expression)> {
    let (asked, arguments) = match expression {
        Expression::Mod(sides) => {
            return Some((
                Asked::Remainder(RemainderSign::Dividend),
                &sides.left,
                &sides.right,
            ));
        }
        Expression::Operator(sides) if matches!(sides.operator.as_deref(), Some(Expression::Var(name)) if name.this == "//") =>
        {
            return Some((Asked::WholeDivide, &sides.this, &sides.expression));
        }
        Expression::Function(call) if is_plain(call, "divide") => {
            (Asked::WholeDivide, call.args.as_slice())
        }
        Expression::Function(call) if is_plain(call, "mod") => (
            Asked::Remainder(RemainderSign::Dividend),
            call.args.as_slice(),
        ),
        _ => return None,
    };
    match arguments {
        [left, right] => Some((asked, left, right)),
        _ => None,
    }
}

/// Two whole numbers answer in the type `+` would. `//` between decimals divides in floating point and cuts nothing, so it is not read. A remainder of decimals holds both sides, and past 38 digits is worked out in floating point, which is not read either.
pub(crate) fn whole_divide(
    asked: Asked,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    let has_float = [left_kind, right_kind]
        .iter()
        .any(|kind| matches!(kind, Kind::Float(_)));
    if has_float && asked == Asked::Remainder(RemainderSign::Dividend) {
        return float_remainder((left, left_kind), (right, right_kind), on_zero);
    }
    if let Some((left_type, right_type)) = whole_sides(left_kind, right_kind) {
        let result = common_type(left_type, right_type)?;
        let operation = operation(
            asked,
            [left_type, right_type, result].map(NumberType::Whole),
            on_zero,
        );
        return Ok((between(operation, left, right), Kind::Whole(result)));
    }
    let has_decimal = [left_kind, right_kind]
        .iter()
        .any(|kind| matches!(kind, Kind::Decimal(_)));
    if asked == Asked::WholeDivide || !has_decimal {
        return Err(Unread::UnsupportedTypes);
    }
    let (left, left_type) = as_decimal((left, left_kind))?;
    let (right, right_type) = as_decimal((right, right_kind))?;
    let whole = |side: DecimalType| side.precision.saturating_sub(side.scale);
    let scale = left_type.scale.max(right_type.scale);
    let result = DecimalType {
        precision: whole(left_type)
            .max(whole(right_type))
            .saturating_add(scale),
        scale,
    };
    if result.precision > MAX_PRECISION {
        return Err(Unread::UnsupportedTypes);
    }
    let operation = operation(
        asked,
        [left_type, right_type, result].map(NumberType::Decimal),
        on_zero,
    );
    Ok((between(operation, left, right), Kind::Decimal(result)))
}

fn operation(
    asked: Asked,
    [dividend, divisor, result]: [NumberType; 3],
    on_zero: OnZero,
) -> Operation {
    match asked {
        Asked::WholeDivide => Operation::WholeDivide {
            dividend,
            divisor,
            result,
            on_zero,
        },
        Asked::Remainder(sign) => Operation::Remainder {
            dividend,
            divisor,
            result,
            sign,
            on_zero,
            fails: RemainderFails::Never,
        },
    }
}
