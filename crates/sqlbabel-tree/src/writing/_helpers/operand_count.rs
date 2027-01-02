//! `operand_count`: how many operands an operation takes.

use crate::operations::models::{MathsFunction, MathsRules, Operation};

/// How many operands `operation` takes.
pub(crate) fn operand_count(operation: Operation) -> usize {
    match operation {
        Operation::Bucket { bounds, .. } => usize::from(bounds) + 1,
        Operation::ExactDivide { .. }
        | Operation::Arithmetic { .. }
        | Operation::WholeArithmetic { .. }
        | Operation::WholeDivide { .. }
        | Operation::Remainder { .. }
        | Operation::FloatArithmetic { .. }
        | Operation::FloatDivide { .. }
        | Operation::FloatRemainder { .. }
        | Operation::FloatReplace { .. }
        | Operation::Power(_)
        | Operation::Maths(MathsRules {
            function: MathsFunction::LongSide,
            ..
        })
        | Operation::Common { .. }
        | Operation::Extreme { .. } => 2,
        Operation::SeededRandom(_)
        | Operation::Negate { .. }
        | Operation::Absolute { .. }
        | Operation::WholeAbsolute { .. }
        | Operation::FloatAbsolute(_)
        | Operation::SquareRoot(_)
        | Operation::DecimalRoot { .. }
        | Operation::DecimalPower { .. }
        | Operation::Maths(_)
        | Operation::ListLength { .. }
        | Operation::ListProduct { .. }
        | Operation::Sign { .. }
        | Operation::FloatSign { .. }
        | Operation::Round { .. }
        | Operation::RoundQuotient { .. }
        | Operation::WholeRound { .. }
        | Operation::WholePower { .. }
        | Operation::CountBits { .. }
        | Operation::WholeDigits { .. }
        | Operation::WholeReplace { .. }
        | Operation::ToWhole { .. }
        | Operation::WholeWithin(_)
        | Operation::DecimalWithin { .. }
        | Operation::WholeNegate { .. }
        | Operation::WholeToDecimal { .. }
        | Operation::ToDecimal { .. }
        | Operation::FloatNegate(_)
        | Operation::FloatCheck { .. }
        | Operation::TruthAsNumber(_)
        | Operation::FloatRound { .. }
        | Operation::FloatRoundDecimals { .. }
        | Operation::FloatRoundTens { .. }
        | Operation::FloatToBigint { .. }
        | Operation::FloatToDecimal { .. }
        | Operation::ToFloat { .. }
        | Operation::MayHideFailure(_)
        | Operation::MayLoseZeroSign => 1,
    }
}
