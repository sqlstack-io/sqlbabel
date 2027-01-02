//! Where a failure that one warehouse does not notice would end as something else: a divide by zero, or a number past the limits of floating point.

use sqlbabel_tree::operations::main::exact::passed_ends::passed_ends;
use sqlbabel_tree::operations::models::{
    AtPole, AtZero, BelowZero, CheckedNull, CommonOf, FloatOnZero, Hides, MathsFunction,
    MathsRules, Nulls, OnZero, Operation, Operator, PastFloat, PastType, PowerLimit, Replaces,
};
use sqlbabel_tree::tree::main::failures::answers_on_zero::answers_on_zero;
use sqlbabel_tree::tree::main::numbers::is_nonzero_number::is_nonzero_number;
use sqlbabel_tree::tree::main::numbers::is_written_number::is_written_number;
use sqlbabel_tree::tree::models::{Node, Value};

use crate::writers::_helpers::float_limits::is_far_inside;

/// Whether `operation` can turn a zero on one side into anything but zero, NULL or an error. In floating point even a multiply or a divide can: beside NaN the answer is NaN, and zero times infinity is NaN too. Every operation is listed, so a new one has to be decided.
pub(crate) fn changes_zero(operation: Operation) -> bool {
    match operation {
        Operation::Arithmetic { operator, .. } | Operation::WholeArithmetic { operator, .. } => {
            operator != Operator::Multiply
        }
        Operation::Common { of, .. } => of != CommonOf::Multiple,
        Operation::SeededRandom(_)
        | Operation::FloatArithmetic { .. }
        | Operation::FloatDivide { .. }
        | Operation::FloatRemainder { .. }
        | Operation::Power(_)
        | Operation::Maths(_)
        | Operation::ListLength { .. }
        | Operation::ListProduct { .. }
        | Operation::FloatCheck { .. }
        | Operation::FloatReplace { .. }
        | Operation::Bucket { .. }
        | Operation::Extreme { .. } => true,
        Operation::ExactDivide { .. }
        | Operation::WholeDivide { .. }
        | Operation::Remainder { .. }
        | Operation::Round { .. }
        | Operation::RoundQuotient { .. }
        | Operation::Negate { .. }
        | Operation::Absolute { .. }
        | Operation::WholeAbsolute { .. }
        | Operation::FloatAbsolute(_)
        | Operation::SquareRoot(_)
        | Operation::DecimalRoot { .. }
        | Operation::DecimalPower { .. }
        | Operation::Sign { .. }
        | Operation::FloatSign { .. }
        | Operation::WholeNegate { .. }
        | Operation::WholeRound { .. }
        | Operation::WholePower { .. }
        | Operation::CountBits { .. }
        | Operation::WholeDigits { .. }
        | Operation::WholeReplace { .. }
        | Operation::ToWhole { .. }
        | Operation::WholeWithin(_)
        | Operation::DecimalWithin { .. }
        | Operation::WholeToDecimal { .. }
        | Operation::ToDecimal { .. }
        | Operation::FloatNegate(_)
        | Operation::TruthAsNumber(_)
        | Operation::FloatRound { .. }
        | Operation::FloatRoundDecimals { .. }
        | Operation::FloatRoundTens { .. }
        | Operation::FloatToBigint { .. }
        | Operation::FloatToDecimal { .. }
        | Operation::ToFloat { .. }
        | Operation::MayHideFailure(_)
        | Operation::MayLoseZeroSign => false,
    }
}

/// Whether `node`, or anything inside it, may give NULL or zero without noticing a failure.
pub(crate) fn can_hide(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    matches!(operation, Operation::MayHideFailure(_)) || operands.iter().any(can_hide)
}

/// Whether `node`, or anything inside it, is a square root that fails below zero.
pub(crate) fn can_fail_below_zero(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    matches!(operation, Operation::SquareRoot(BelowZero::Error))
        || operands.iter().any(can_fail_below_zero)
}

/// Whether `node`, or anything inside it, can fail on a divide by zero. A power does so for zero to a negative number, and a cosecant for zero.
pub(crate) fn can_divide_by_zero(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    matches!(
        operation,
        Operation::ExactDivide {
            on_zero: OnZero::Error | OnZero::ErrorEvenIfDividendNull,
            ..
        } | Operation::WholeDivide {
            on_zero: OnZero::Error | OnZero::ErrorEvenIfDividendNull,
            ..
        } | Operation::Remainder {
            on_zero: OnZero::Error | OnZero::ErrorEvenIfDividendNull,
            ..
        } | Operation::FloatDivide {
            on_zero: FloatOnZero::Error | FloatOnZero::ErrorUnlessNan,
            ..
        } | Operation::FloatRemainder {
            on_zero: FloatOnZero::Error | FloatOnZero::ErrorUnlessNan,
            ..
        } | Operation::Power(_)
            | Operation::Maths(MathsRules {
                function: MathsFunction::Cosecant(AtZero::Error)
                    | MathsFunction::Gamma(AtPole::Error)
                    | MathsFunction::LogGamma(AtPole::Error),
                ..
            })
    ) || operands.iter().any(can_divide_by_zero)
}

/// Whether one of these sides can be NULL beside a cast that fails past its type, which one warehouse notices and another does not.
pub(crate) fn can_hide_a_cast(sides: &[Node]) -> bool {
    sides.iter().filter(|side| !is_written_number(side)).count() > 1
        && sides.iter().any(can_fail_to_cast)
}

/// Whether `node`, or anything inside it, is a cast to a whole number that fails past its type.
fn can_fail_to_cast(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    matches!(*operation, Operation::ToWhole { value, result, past: PastType::Error, .. }
        if passed_ends(value, result) != [false, false])
        || operands.iter().any(can_fail_to_cast)
}

/// Whether `operation` can turn a NULL on one side into an ordinary number, or into false.
pub(crate) fn skips_null(operation: Operation) -> bool {
    matches!(
        operation,
        Operation::Extreme {
            nulls: Nulls::Skipped,
            ..
        } | Operation::FloatCheck {
            null: CheckedNull::False,
            ..
        } | Operation::FloatReplace {
            replaces: Replaces::NotFiniteOrNull,
            ..
        }
    )
}

/// Whether `node`, or anything inside it, is a multiply that may give zero without noticing a failure. NULL, the other answer it may give, stays NULL whatever is done to it, except by an operation that `skips_null`.
pub(crate) fn can_hide_as_zero(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    let multiplies = |inside: &Node| {
        matches!(
            inside,
            Node::Operation {
                operation: Operation::Arithmetic {
                    operator: Operator::Multiply,
                    ..
                },
                ..
            }
        )
    };
    (matches!(
        operation,
        Operation::MayHideFailure(Hides::BesideZeroOrNull)
    ) && operands.iter().any(multiplies))
        || operands.iter().any(can_hide_as_zero)
}

/// Whether `node`, as it was read, gives NULL for a zero on one side, and a side of it can fail on the source where a warehouse with other limits goes on to NULL. That side does so beside another that is NULL, and where it becomes the zero. The other side also does so beside the zero.
pub(crate) fn hides_a_limit(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    let can_be_zero = |side: &Node| fails_past(side, true) || large_can_vanish(side);
    let (other, over) = match (*operation, operands.as_slice()) {
        (Operation::Maths(rules), [side])
            if rules.function == MathsFunction::Cosecant(AtZero::Null) =>
        {
            return can_be_zero(side);
        }
        (Operation::Power(rules), [base, exponent])
            if rules.zero_to_negative == PowerLimit::Null =>
        {
            (exponent, base)
        }
        (_, [dividend, divisor]) if answers_on_zero(*operation) => (dividend, divisor),
        _ => return false,
    };
    (fails_past(other, false) && !is_nonzero_number(over) && !shares_a_column(other, over))
        || (fails_past(over, false) && !is_written_number(other) && !shares_a_column(over, other))
        || can_be_zero(over)
}

/// Whether a number too large inside `node` can end as zero once it is infinity, as the 1 / (a + a) in a divide by it does. The operations listed keep infinity, or make it NaN. Any other one is taken to lose it.
fn large_can_vanish(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    let loses = match *operation {
        Operation::FloatDivide { .. } => {
            operands.get(1).is_some_and(|side| fails_past(side, false))
        }
        Operation::FloatArithmetic { .. }
        | Operation::FloatNegate(_)
        | Operation::FloatAbsolute(_)
        | Operation::FloatRound { .. }
        | Operation::FloatRoundDecimals { .. }
        | Operation::FloatRoundTens { .. }
        | Operation::SquareRoot(_)
        | Operation::ToFloat { .. }
        | Operation::MayHideFailure(_) => false,
        _ => operands.iter().any(|side| fails_past(side, false)),
    };
    loses || operands.iter().any(large_can_vanish)
}

/// Whether `node`, or anything inside it, fails for a number too large, or with `too_small` for one too close to zero. Adding and subtracting never give one too close to zero.
fn fails_past(node: &Node, too_small: bool) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    let past = match *operation {
        Operation::FloatArithmetic {
            operator: Operator::Add | Operator::Subtract,
            ..
        } if too_small => None,
        Operation::FloatArithmetic { past, .. }
        | Operation::FloatDivide { past, .. }
        | Operation::ListLength { past, .. }
        | Operation::ListProduct { past, .. } => Some(past),
        Operation::Power(rules) => Some(rules.past),
        Operation::Maths(rules) => Some(rules.past),
        _ => None,
    };
    let itself = match past {
        Some(PastFloat::Error) => true,
        Some(PastFloat::ErrorOrZero) => !too_small,
        Some(PastFloat::InfinityOrZero | PastFloat::NullOrZero) | None => false,
    };
    (itself && !operands.iter().all(is_far_inside))
        || operands.iter().any(|side| fails_past(side, too_small))
}

/// Whether `sum` only adds or subtracts the column `other` and one more column or number. It is then NULL where the column is, and the other number itself where the column is zero, so it does not fail there.
fn shares_a_column(sum: &Node, other: &Node) -> bool {
    let Node::Operation {
        operation:
            Operation::FloatArithmetic {
                operator: Operator::Add | Operator::Subtract,
                ..
            },
        operands,
    } = sum
    else {
        return false;
    };
    matches!(other, Node::Column(_))
        && operands.contains(other)
        && operands.iter().all(|side| {
            matches!(
                side,
                Node::Column(_)
                    | Node::Value(Value::Integer(_) | Value::Decimal(_) | Value::Double(_))
            )
        })
}
