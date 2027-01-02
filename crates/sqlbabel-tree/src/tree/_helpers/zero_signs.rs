//! `zero_signs`: which zeros an expression can give in floating point, on BigQuery.

use crate::operations::models::{
    AtPole, AtZero, ExtremeOf, FloatOnZero, FloatSource, LengthOf, MathsFunction, MathsRules,
    Operation, Operator, PowerLimit, PowerRules, Rounding, ZeroSign,
};
use crate::tree::models::{Node, Value, ZeroSigns};

/// No zero in floating point.
const NONE: ZeroSigns = ZeroSigns {
    plus: false,
    minus: false,
};
/// Only a zero without a minus sign.
const PLUS: ZeroSigns = ZeroSigns {
    plus: true,
    minus: false,
};
/// Either zero.
const BOTH: ZeroSigns = ZeroSigns {
    plus: true,
    minus: true,
};

/// The zeros `node` can give. BigQuery stores -0 as 0, so a column never holds one.
pub(crate) fn zero_signs(node: &Node) -> ZeroSigns {
    match node {
        Node::Column(_) => PLUS,
        Node::Value(Value::Double(number)) => ZeroSigns {
            plus: number.bits == 0.0_f64.to_bits(),
            minus: number.bits == (-0.0_f64).to_bits(),
        },
        Node::Value(Value::Integer(number)) => ZeroSigns {
            plus: *number == 0,
            minus: false,
        },
        Node::Value(Value::Decimal(number)) => ZeroSigns {
            plus: number.unscaled == 0,
            minus: false,
        },
        Node::Value(Value::Null | Value::Boolean(_) | Value::Text(_)) => NONE,
        Node::Operation {
            operation,
            operands,
        } => given(*operation, operands),
    }
}

/// The zeros `operation` can give. Every operation is listed, so a new one has to be decided.
fn given(operation: Operation, operands: &[Node]) -> ZeroSigns {
    let first = operands.first().map_or(NONE, zero_signs);
    let second = operands.get(1).map_or(NONE, zero_signs);
    match operation {
        Operation::FloatArithmetic {
            operator: Operator::Multiply,
            ..
        }
        | Operation::FloatDivide { .. }
        | Operation::FloatRemainder { .. }
        | Operation::ListProduct { .. }
        | Operation::ToFloat {
            value: FloatSource::Double,
            ..
        }
        | Operation::FloatRound {
            rounding:
                Rounding::HalfAwayFromZero | Rounding::HalfToEven | Rounding::TowardZero | Rounding::Up,
            zero: ZeroSign::Kept,
            ..
        }
        | Operation::FloatRoundDecimals {
            zero: ZeroSign::Kept,
            ..
        }
        | Operation::FloatRoundTens {
            zero: ZeroSign::Kept,
            ..
        }
        | Operation::Maths(MathsRules {
            function: MathsFunction::Gamma(_),
            ..
        }) => BOTH,
        Operation::FloatArithmetic {
            operator: Operator::Add,
            ..
        } => ZeroSigns {
            plus: true,
            minus: first.minus && second.minus,
        },
        Operation::FloatArithmetic {
            operator: Operator::Subtract,
            ..
        } => ZeroSigns {
            plus: true,
            minus: first.minus && second.plus,
        },
        Operation::FloatRound {
            rounding: Rounding::Down,
            zero: ZeroSign::Kept,
            ..
        } => ZeroSigns {
            plus: true,
            minus: first.minus,
        },
        Operation::FloatNegate(_) => ZeroSigns {
            plus: first.minus,
            minus: first.plus,
        },
        Operation::FloatSign {
            zero: ZeroSign::Kept,
            ..
        }
        | Operation::SquareRoot(_)
        | Operation::ToFloat {
            value: FloatSource::Single,
            ..
        }
        | Operation::Maths(MathsRules {
            function: MathsFunction::LogOfOnePlus(_) | MathsFunction::ErrorFunction,
            ..
        })
        | Operation::MayHideFailure(_)
        | Operation::MayLoseZeroSign => first,
        Operation::FloatReplace { .. }
        | Operation::Extreme {
            value: ExtremeOf::Float { .. },
            ..
        } => ZeroSigns {
            plus: first.plus || second.plus,
            minus: first.minus || second.minus,
        },
        Operation::Power(_) => ZeroSigns {
            plus: true,
            minus: operands.get(1).is_none_or(can_be_odd),
        },
        Operation::FloatAbsolute(_)
        | Operation::FloatRound {
            zero: ZeroSign::Dropped,
            ..
        }
        | Operation::FloatRoundDecimals {
            zero: ZeroSign::Dropped,
            ..
        }
        | Operation::FloatRoundTens {
            zero: ZeroSign::Dropped,
            ..
        }
        | Operation::FloatSign {
            zero: ZeroSign::Dropped,
            ..
        }
        | Operation::Sign { .. }
        | Operation::ToFloat {
            value: FloatSource::Exact(_),
            ..
        }
        | Operation::ListLength {
            of: LengthOf::Sizes | LengthOf::Squares | LengthOf::SquaresSum | LengthOf::Largest,
            ..
        }
        | Operation::Maths(MathsRules {
            function:
                MathsFunction::LongSide
                | MathsFunction::PowerOfTwo
                | MathsFunction::ErrorFunctionRest
                | MathsFunction::LogGamma(_),
            ..
        })
        | Operation::SeededRandom(_) => PLUS,
        Operation::Maths(MathsRules {
            function: MathsFunction::Secant | MathsFunction::Cosecant(_),
            ..
        })
        | Operation::Extreme {
            value: ExtremeOf::Exact { .. },
            ..
        }
        | Operation::ExactDivide { .. }
        | Operation::Arithmetic { .. }
        | Operation::Negate { .. }
        | Operation::Absolute { .. }
        | Operation::Round { .. }
        | Operation::RoundQuotient { .. }
        | Operation::WholeArithmetic { .. }
        | Operation::WholeNegate { .. }
        | Operation::WholeAbsolute { .. }
        | Operation::CountBits { .. }
        | Operation::WholeDigits { .. }
        | Operation::ToWhole { .. }
        | Operation::WholeWithin(_)
        | Operation::DecimalWithin { .. }
        | Operation::WholeReplace { .. }
        | Operation::Common { .. }
        | Operation::WholeRound { .. }
        | Operation::WholeDivide { .. }
        | Operation::Remainder { .. }
        | Operation::WholeToDecimal { .. }
        | Operation::ToDecimal { .. }
        | Operation::DecimalRoot { .. }
        | Operation::DecimalPower { .. }
        | Operation::FloatCheck { .. }
        | Operation::TruthAsNumber(_)
        | Operation::FloatToBigint { .. }
        | Operation::FloatToDecimal { .. }
        | Operation::WholePower { .. }
        | Operation::Bucket { .. } => NONE,
    }
}

/// Whether the sign of a zero at `position` among `operands` can change an answer that is not zero: where that zero gives an infinity.
pub(crate) fn shows_zero_sign(operation: Operation, operands: &[Node], position: usize) -> bool {
    match operation {
        Operation::FloatDivide {
            on_zero: FloatOnZero::InfinityOrNan,
            ..
        } => position == 1,
        Operation::Power(PowerRules {
            zero_to_negative: PowerLimit::Float,
            ..
        }) => position == 0 && operands.get(1).is_none_or(can_be_odd_below_zero),
        Operation::Maths(MathsRules {
            function:
                MathsFunction::Cosecant(AtZero::Infinity) | MathsFunction::Gamma(AtPole::Float),
            ..
        }) => true,
        _ => false,
    }
}

/// Whether an exponent can be an odd whole number. Only a number written in the query is known not to be.
fn can_be_odd(exponent: &Node) -> bool {
    written(exponent).is_none_or(|number| (number.abs() % 2.0).to_bits() == 1.0_f64.to_bits())
}

/// Whether it can be one below zero.
fn can_be_odd_below_zero(exponent: &Node) -> bool {
    written(exponent).is_none_or(f64::is_sign_negative) && can_be_odd(exponent)
}

/// The floating-point number that one written in the query becomes, so 3.00000000000000001 is 3.
fn written(node: &Node) -> Option<f64> {
    let text = match node {
        Node::Value(Value::Integer(number)) => number.to_string(),
        Node::Value(Value::Decimal(number)) => format!("{}e-{}", number.unscaled, number.scale),
        Node::Value(Value::Double(number)) => return Some(f64::from_bits(number.bits)),
        Node::Operation {
            operation: Operation::ToFloat { .. },
            operands,
        } => return operands.first().and_then(written),
        _ => return None,
    };
    let Ok(number) = text.parse::<f64>() else {
        return None;
    };
    Some(number)
}
