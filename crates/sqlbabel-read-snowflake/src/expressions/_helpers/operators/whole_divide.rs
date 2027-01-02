//! `MOD` and `%`: what a divide leaves.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{
    DecimalType, NumberType, OnZero, Operation, RemainderFails, RemainderSign,
};
use sqlbabel_tree::tree::models::{ColumnType, Node, Unread};

use crate::expressions::_helpers::functions::round::is_plain;
use crate::expressions::_helpers::numbers::float::{float_remainder, is_float};
use crate::expressions::_helpers::operators::hidden::between;

/// The most digits a Snowflake number holds.
const MAX_PRECISION: u8 = 38;
/// The fewest digits before the point that `MOD` answers with, where 38 allow them.
const LEAST_WHOLE: u8 = 2;

/// The two sides of a remainder. Snowflake has no whole-number divide of its own.
pub(crate) fn asked(expression: &Expression) -> Option<(&Expression, &Expression)> {
    match expression {
        Expression::Mod(sides) => Some((&sides.left, &sides.right)),
        Expression::Function(call) if is_plain(call, "MOD") => match call.args.as_slice() {
            [left, right] => Some((left, right)),
            _ => None,
        },
        _ => None,
    }
}

/// The answer's type holds both sides, and at least two digits before the point. Past 38 digits Snowflake fails on lining them up even when the answer is small, so that is not read.
pub(crate) fn remainder(
    (left, left_kind): (Node, ColumnType),
    (right, right_kind): (Node, ColumnType),
    on_zero: OnZero,
) -> Result<(Node, ColumnType), Unread> {
    if is_float(left_kind, right_kind) {
        return float_remainder((left, left_kind), (right, right_kind), on_zero);
    }
    let (ColumnType::Decimal(dividend), ColumnType::Decimal(divisor)) = (left_kind, right_kind)
    else {
        return Err(Unread::UnsupportedTypes);
    };
    let whole = |side: DecimalType| side.precision.saturating_sub(side.scale);
    let scale = dividend.scale.max(divisor.scale);
    let lined_up = whole(dividend).max(whole(divisor)).saturating_add(scale);
    if lined_up > MAX_PRECISION {
        return Err(Unread::UnsupportedTypes);
    }
    let least = LEAST_WHOLE.saturating_add(scale).min(MAX_PRECISION);
    let result = DecimalType {
        precision: lined_up.max(least),
        scale,
    };
    let operation = Operation::Remainder {
        dividend: NumberType::Decimal(dividend),
        divisor: NumberType::Decimal(divisor),
        result: NumberType::Decimal(result),
        sign: RemainderSign::Dividend,
        on_zero,
        fails: RemainderFails::Never,
    };
    Ok((between(operation, left, right), ColumnType::Decimal(result)))
}
