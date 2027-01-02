//! `TRY`, which gives NULL where anything inside it fails.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::traversal::main::for_each_child::for_each_child;
use sqlbabel_tree::operations::main::exact::exact_extreme::exact_extreme;
use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::main::exact::exact_rounded::exact_rounded;
use sqlbabel_tree::operations::main::exact::exact_whole::exact_whole;
use sqlbabel_tree::operations::main::exact::holds_whole::holds_whole;
use sqlbabel_tree::operations::main::exact::passed_ends::passed_ends;
use sqlbabel_tree::operations::main::exact::rounds_past::rounds_past;
use sqlbabel_tree::operations::models::{
    DecimalType, DigitsBelowZero, DivideResult, ExtremeOf, NumberType, OnZero, Operation, Operator,
    PastRounding, PastType, Steps,
};
use sqlbabel_tree::tree::main::numbers::is_nonzero_number::is_nonzero_number;
use sqlbabel_tree::tree::models::{Node, TypedColumn, Unread, Value};

use crate::expressions::_helpers::operators::divide::divisor;
use crate::expressions::_helpers::reading::typed::{is_plain, typed};
use crate::expressions::models::Kind;

/// What `TRY` is asked about.
pub(crate) fn asked(expression: &Expression) -> Option<&Expression> {
    match expression {
        Expression::Function(call) if is_plain(call, "try") => match call.args.as_slice() {
            [value] => Some(value),
            _ => None,
        },
        _ => None,
    }
}

/// Every step that can fail gives NULL instead, and every step around it passes the NULL on. It no longer matters whether DuckDB notices a failure.
pub(crate) fn any_failure((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    Ok((null_on_failure(value)?.0, kind))
}

/// Whether a side that can fail comes after one with a `TRY`. In a table of one row, DuckDB does not work that side out when the `TRY` is NULL, and misses the failure. In one of two rows it fails. Inside a `TRY` both are NULL.
pub(crate) fn hides_a_later_side(expression: &Expression, columns: &[TypedColumn]) -> bool {
    if asked(expression).is_some() {
        return false;
    }
    let mut is_after_try = false;
    let mut is_hidden = false;
    for_each_child(expression, |_, side| {
        is_hidden |= hides_a_later_side(side, columns) || (is_after_try && can_fail(side, columns));
        is_after_try |= has_try(side);
    });
    is_hidden
}

fn has_try(expression: &Expression) -> bool {
    let mut is_found = asked(expression).is_some();
    for_each_child(expression, |_, side| is_found |= has_try(side));
    is_found
}

/// Whether working `side` out can fail. One that is not read might. The name of an operator is not worked out.
fn can_fail(side: &Expression, columns: &[TypedColumn]) -> bool {
    if matches!(side, Expression::Var(_)) {
        return false;
    }
    typed(divisor(side, OnZero::Error).0, columns)
        .and_then(|(node, _)| null_on_failure(node))
        .map_or(true, |(_, is_changed)| is_changed)
}

/// The same value, and whether a step in it gives NULL where it failed before. `greatest` and `least` would skip such a NULL, so they are not read around one.
fn null_on_failure(node: Node) -> Result<(Node, bool), Unread> {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return Ok((node, false));
    };
    let mut is_changed = false;
    let mut sides = Vec::with_capacity(operands.len());
    for operand in operands {
        let (side, side_changed) = null_on_failure(operand)?;
        is_changed |= side_changed;
        sides.push(side);
    }
    if matches!(operation, Operation::MayHideFailure(_)) {
        let only = sides.pop().ok_or(Unread::Unsupported)?;
        return Ok((only, is_changed));
    }
    if is_changed && matches!(operation, Operation::Extreme { .. }) {
        return Err(Unread::Unsupported);
    }
    if let Operation::WholeAbsolute { value, .. } = operation
        && value.signed
    {
        sides = vec![Node::Operation {
            operation: Operation::WholeNegate {
                value,
                result: value,
                past: PastType::Null,
            },
            operands: sides,
        }];
        is_changed = true;
    }
    let safe = safe_step(operation, sides.get(1))?;
    let node = Node::Operation {
        operation: safe,
        operands: sides,
    };
    Ok((node, is_changed || safe != operation))
}

/// `operation` with NULL for its own failures, and unchanged where it has none. A decimal divide has room for every answer but one that loses decimals and is rounded up to another digit. DuckDB also fails where one side of a decimal add, subtract, `greatest` or `least` does not fit the answer's type, even if the answer does, so that is not read.
fn safe_step(operation: Operation, second: Option<&Node>) -> Result<Operation, Unread> {
    let by_nonzero = second.is_some_and(is_nonzero_number);
    let by_minus_one = second == Some(&Node::Value(Value::Integer(-1)));
    let mut safe = operation;
    match &mut safe {
        Operation::WholeArithmetic {
            operator,
            left,
            right,
            result,
            past,
        } if exact_whole(*operator, *left, *right)
            .is_none_or(|exact| !holds_whole(*result, exact)) =>
        {
            *past = PastType::Null;
        }
        Operation::ToWhole {
            value,
            result,
            past,
            ..
        } if passed_ends(*value, *result) != [false, false] => {
            *past = PastType::Null;
        }
        Operation::WholeNegate { past, .. } | Operation::Common { past, .. } => {
            *past = PastType::Null;
        }
        Operation::WholeRound {
            digits,
            rounding,
            value,
            result,
            past,
        } if value == result && rounds_past(*result, *digits, *rounding) => {
            *past = PastRounding::Null;
        }
        Operation::Arithmetic {
            operator,
            left,
            right,
            result,
            steps,
        } => {
            let exact = exact_result(*operator, *left, *right).ok_or(Unread::Unsupported)?;
            let longest = whole_digits(*left).max(whole_digits(*right));
            if *operator != Operator::Multiply && longest > whole_digits(*result) {
                return Err(Unread::Unsupported);
            }
            if whole_digits(exact) > whole_digits(*result) {
                *steps = Steps::ExactOrNull;
            }
        }
        Operation::Round {
            value,
            digits,
            rounding,
            result,
            past,
        } if exact_rounded(*value, *digits, *rounding)
            .is_none_or(|exact| whole_digits(exact) > whole_digits(*result)) =>
        {
            *past = PastRounding::Null;
        }
        Operation::WholeDivide {
            dividend: NumberType::Whole(left),
            divisor: NumberType::Whole(right),
            result: NumberType::Whole(result),
            on_zero,
        } if left == result && left.signed && right.signed && (by_minus_one || !by_nonzero) => {
            *on_zero = OnZero::NullOrTooLarge;
        }
        Operation::ExactDivide {
            dividend,
            divisor,
            result: DivideResult::Fixed(result),
            on_zero,
            ..
        } if dividend.scale > divisor.scale.saturating_add(result.scale) => {
            *on_zero = OnZero::NullOrTooLarge;
        }
        Operation::WholeDivide { on_zero, .. }
        | Operation::ExactDivide { on_zero, .. }
        | Operation::Remainder { on_zero, .. }
            if !by_nonzero =>
        {
            *on_zero = OnZero::Null;
        }
        Operation::WholeDigits {
            value, below_zero, ..
        } if value.signed && *below_zero == DigitsBelowZero::Error => {
            *below_zero = DigitsBelowZero::Null;
        }
        Operation::Extreme {
            value:
                ExtremeOf::Exact {
                    left,
                    right,
                    result,
                },
            ..
        } => {
            let digits = |kinds: &[NumberType]| exact_extreme(kinds).map(whole_digits);
            if digits(&[*left, *right]) > digits(&[*result]) {
                return Err(Unread::Unsupported);
            }
        }
        _ => {}
    }
    Ok(safe)
}

/// How many digits are before the point.
fn whole_digits(kind: DecimalType) -> u8 {
    kind.precision.saturating_sub(kind.scale)
}
