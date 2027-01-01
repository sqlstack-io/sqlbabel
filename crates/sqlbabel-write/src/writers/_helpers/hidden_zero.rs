//! Where a divide by zero that went unnoticed would end as something other than NULL or zero.

use sqlbabel_tree::operations::main::exact::passed_ends::passed_ends;
use sqlbabel_tree::operations::models::{
    AtPole, AtZero, BelowZero, CheckedNull, CommonOf, FloatOnZero, Hides, MathsFunction,
    MathsRules, Nulls, OnZero, Operation, Operator, PastType, Replaces,
};
use sqlbabel_tree::tree::main::is_written_number::is_written_number;
use sqlbabel_tree::tree::models::Node;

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
        | Operation::Sign { .. }
        | Operation::FloatSign { .. }
        | Operation::WholeNegate { .. }
        | Operation::WholeRound { .. }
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
        | Operation::FloatToBigint { .. }
        | Operation::ToFloat { .. }
        | Operation::MayHideFailure(_) => false,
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
