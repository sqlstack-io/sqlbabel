//! `operation_name`: what a refusal calls an operation.

use crate::operations::models::{
    BucketOf, CommonOf, ExtremeOf, FloatIs, MathsFunction, Operation, Operator, Pick,
};

/// The name of `operation` in a refusal.
pub fn operation_name(operation: Operation) -> &'static str {
    match operation {
        Operation::SeededRandom(_) => "random number from a seed",
        Operation::ExactDivide { .. } => "exact divide",
        Operation::Arithmetic { operator, .. } => match operator {
            Operator::Add => "add",
            Operator::Subtract => "subtract",
            Operator::Multiply => "multiply",
        },
        Operation::Negate { .. } => "negate",
        Operation::Absolute { .. } => "absolute value",
        Operation::Sign { .. } => "sign",
        Operation::Round { .. } => "round",
        Operation::RoundQuotient { .. } => "round a PostgreSQL divide",
        Operation::WholeArithmetic { operator, .. } => match operator {
            Operator::Add => "add whole numbers",
            Operator::Subtract => "subtract whole numbers",
            Operator::Multiply => "multiply whole numbers",
        },
        Operation::WholeNegate { .. } => "negate a whole number",
        Operation::WholeAbsolute { .. } => "absolute value of a whole number",
        Operation::WholePower { .. } => "whole power that stops at the largest number",
        Operation::CountBits { .. } => "count of the 1 bits",
        Operation::WholeDigits { .. } => "digits of a whole number",
        Operation::WholeReplace { .. } => "replace a whole number",
        Operation::ToWhole { .. } => "cast to a whole number",
        Operation::WholeWithin(_) => "whole number that must fit its type",
        Operation::DecimalWithin { .. } => "decimal that must fit its type",
        Operation::Common {
            of: CommonOf::Divisor,
            ..
        } => "greatest common divisor",
        Operation::Common {
            of: CommonOf::Multiple,
            ..
        } => "lowest common multiple",
        Operation::WholeRound { .. } => "round a whole number",
        Operation::WholeDivide { .. } => "whole-number divide",
        Operation::Remainder { .. } => "remainder",
        Operation::WholeToDecimal { .. } => "whole number as a decimal",
        Operation::ToDecimal { .. } => "cast to a decimal",
        Operation::FloatArithmetic { operator, .. } => match operator {
            Operator::Add => "add floating-point numbers",
            Operator::Subtract => "subtract floating-point numbers",
            Operator::Multiply => "multiply floating-point numbers",
        },
        Operation::FloatDivide { .. } => "divide floating-point numbers",
        Operation::FloatRemainder { .. } => "remainder of floating-point numbers",
        Operation::FloatNegate(_) => "negate a floating-point number",
        Operation::SquareRoot(_) => "square root",
        Operation::DecimalRoot { .. } => "square root of a decimal",
        Operation::DecimalPower { .. } => "whole power of a decimal",
        Operation::Power(_) => "power",
        Operation::Maths(rules) => match rules.function {
            MathsFunction::LongSide => "long side of a right triangle",
            MathsFunction::LogOfOnePlus(_) => "logarithm of 1 plus a number",
            MathsFunction::Secant => "secant",
            MathsFunction::Cosecant(_) => "cosecant",
            MathsFunction::ErrorFunction => "error function",
            MathsFunction::ErrorFunctionRest => "1 less the error function",
            MathsFunction::Gamma(_) => "gamma",
            MathsFunction::LogGamma(_) => "logarithm of gamma",
            MathsFunction::PowerOfTwo => "2 to the power of a number",
        },
        Operation::ListLength { .. } => "length of a list as a vector",
        Operation::ListProduct { .. } => "product of a list in order",
        Operation::FloatAbsolute(_) => "absolute value of a floating-point number",
        Operation::FloatSign { .. } => "sign of a floating-point number",
        Operation::FloatCheck { is, .. } => match is {
            FloatIs::Nan => "is not a number",
            FloatIs::Infinite => "is infinite",
            FloatIs::Finite => "is finite",
        },
        Operation::TruthAsNumber(_) => "true or false as a number",
        Operation::FloatReplace { .. } => "replace a floating-point number",
        Operation::FloatRound { .. } => "round a floating-point number",
        Operation::FloatRoundDecimals { .. } => "round a floating-point number to decimals",
        Operation::FloatRoundTens { .. } => "round a floating-point number to tens",
        Operation::FloatToBigint { .. } => "round a floating-point number into a BIGINT",
        Operation::FloatToDecimal { .. } => "cast a floating-point number to a decimal",
        Operation::ToFloat { .. } => "number as floating point",
        Operation::Extreme { pick, value, .. } => match (pick, value) {
            (Pick::Greatest, ExtremeOf::Exact { .. }) => "greatest",
            (Pick::Least, ExtremeOf::Exact { .. }) => "least",
            (Pick::Greatest, ExtremeOf::Float { .. }) => "greatest floating-point number",
            (Pick::Least, ExtremeOf::Float { .. }) => "least floating-point number",
        },
        Operation::Bucket { of, .. } => match of {
            BucketOf::Exact { .. } => "bucket from a list of bounds",
            BucketOf::Double(_) => "bucket of a floating-point number from a list of bounds",
        },
        Operation::MayHideFailure(_) => "failure that may go unnoticed",
        Operation::MayLoseZeroSign => "zero that may lose its sign",
    }
}
