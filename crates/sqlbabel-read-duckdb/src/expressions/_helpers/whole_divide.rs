//! `//`, `%` and `mod`.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{
    DecimalType, NumberType, OnZero, Operation, RemainderSign,
};
use sqlbabel_tree::tree::main::can_divide_by_zero::can_divide_by_zero;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::typed::is_plain;
use crate::expressions::_helpers::whole::{as_decimal, common_type, whole_sides};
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
        Expression::Operator(sides)
            if matches!(sides.operator.as_deref(), Some(Expression::Var(name)) if name.this == "//") =>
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
    if let Some((left_type, right_type)) = whole_sides(left_kind, right_kind) {
        let result = common_type(left_type, right_type)?;
        let operation = operation(
            asked,
            [left_type, right_type, result].map(NumberType::Whole),
            on_zero,
        );
        return Ok((node(operation, left, right)?, Kind::Whole(result)));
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
    Ok((node(operation, left, right)?, Kind::Decimal(result)))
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
        },
    }
}

/// The node, or a refusal when a side can divide by zero itself: whether that goes unnoticed here was not measured.
fn node(operation: Operation, left: Node, right: Node) -> Result<Node, Unread> {
    if can_divide_by_zero(&left) || can_divide_by_zero(&right) {
        return Err(Unread::Unsupported);
    }
    Ok(Node::Operation {
        operation,
        operands: vec![left, right],
    })
}
