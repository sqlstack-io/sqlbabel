//! `narrowed`: an answer with more digits than the warehouse holds, in the widest type it has.

use sqlbabel_tree::operations::main::exact::exact_decimal::exact_decimal;
use sqlbabel_tree::operations::main::exact::exact_extreme::exact_extreme;
use sqlbabel_tree::operations::main::exact::exact_quotient::exact_quotient;
use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::main::exact::exact_rounded::exact_rounded;
use sqlbabel_tree::operations::models::{
    BucketOf, DecimalType, DivideResult, ExtremeOf, NumberType, Operation, Operator, PastRounding,
    Rounding, SignOf, SignType, Steps, WholeType,
};
use sqlbabel_tree::tree::main::shapes::exact_remainder::exact_remainder;
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::constants::{FEWEST_WHOLE, MAX_PRECISION};

/// The fewest digits before the point that Snowflake's `ABS` answers with.
const LEAST_WHOLE: u8 = 2;
/// What holds -1, 0 and 1.
const ONE_DIGIT: DecimalType = DecimalType {
    precision: 1,
    scale: 0,
};

/// The same calculation in `warehouse`'s widest type that keeps every decimal the answer has. Only digits before the point are given up, and `FEWEST_WHOLE` must be left. Each side of an add or subtract must fit that type: 38-digit warehouses line up the sides first, and would fail on two large ones even when their sum is small. `None` when the type is not too wide, or that cannot be done.
pub(crate) fn narrowed(operation: Operation, warehouse: Warehouse) -> Option<Operation> {
    if let Operation::Round {
        value,
        digits,
        rounding,
        past: PastRounding::Error,
        ..
    } = operation
    {
        return narrowed_round(value, digits, rounding, warehouse);
    }
    if let Operation::WholeDivide {
        dividend,
        divisor,
        on_zero,
        ..
    } = operation
    {
        return Some(Operation::WholeDivide {
            dividend,
            divisor,
            result: longest_whole(dividend, divisor, warehouse)?,
            on_zero,
        });
    }
    if let Operation::Extreme { .. } = operation {
        return narrowed_extreme(operation, warehouse);
    }
    let Operation::Arithmetic {
        operator,
        left,
        right,
        result,
        steps: Steps::Exact,
    } = operation
    else {
        return None;
    };
    let exact = exact_result(operator, left, right)?;
    let scale = result.scale.min(exact.scale);
    let held = match warehouse {
        Warehouse::Snowflake | Warehouse::Databricks | Warehouse::DuckDb => {
            MAX_PRECISION.checked_sub(scale)?
        }
        Warehouse::BigQuery => MAX_PRECISION,
        Warehouse::Postgres | Warehouse::ClickHouse => return None,
    };
    let sides_fit = operator == Operator::Multiply || whole(left).max(whole(right)) <= held;
    if whole(result) <= held || held < FEWEST_WHOLE || !sides_fit {
        return None;
    }
    Some(Operation::Arithmetic {
        operator,
        left,
        right,
        result: DecimalType {
            precision: held.checked_add(scale)?,
            scale,
        },
        steps: Steps::Exact,
    })
}

/// A greatest or least whose sides together have more digits than `warehouse` holds. It fails on a side that needs them, even one that is not the answer.
fn narrowed_extreme(operation: Operation, warehouse: Warehouse) -> Option<Operation> {
    let mut other = operation;
    let Operation::Extreme {
        value:
            ExtremeOf::Exact {
                left,
                right,
                result: NumberType::Decimal(result),
            },
        ..
    } = &mut other
    else {
        return None;
    };
    let scale = exact_extreme(&[*left, *right])?.scale.min(result.scale);
    let held = match warehouse {
        Warehouse::Snowflake | Warehouse::Databricks | Warehouse::DuckDb => {
            MAX_PRECISION.checked_sub(scale)?
        }
        Warehouse::BigQuery => MAX_PRECISION,
        Warehouse::Postgres | Warehouse::ClickHouse => return None,
    };
    if whole(*result) <= held || held < FEWEST_WHOLE {
        return None;
    }
    *result = DecimalType {
        precision: held.checked_add(scale)?,
        scale,
    };
    Some(other)
}

/// The type `warehouse` cuts a quotient to when it has none that holds every answer. Databricks's `DIV` always gives a BIGINT, and Snowflake's divide keeps 6 decimals or more beside the answer.
fn longest_whole(
    dividend: NumberType,
    divisor: NumberType,
    warehouse: Warehouse,
) -> Option<NumberType> {
    match warehouse {
        Warehouse::Databricks => Some(NumberType::Whole(WholeType {
            bits: 64,
            signed: true,
        })),
        Warehouse::Snowflake => {
            let scale = exact_decimal(dividend)?
                .scale
                .max(exact_decimal(divisor)?.scale);
            let precision =
                MAX_PRECISION.checked_sub(scale.max(scale.saturating_add(6).min(12)))?;
            (precision >= FEWEST_WHOLE).then_some(NumberType::Decimal(DecimalType {
                precision,
                scale: 0,
            }))
        }
        Warehouse::DuckDb | Warehouse::BigQuery => Some(NumberType::Decimal(DecimalType {
            precision: MAX_PRECISION,
            scale: 0,
        })),
        Warehouse::Postgres | Warehouse::ClickHouse => None,
    }
}

/// A rounding whose answer can have one digit more than `warehouse` holds.
fn narrowed_round(
    value: DecimalType,
    digits: i8,
    rounding: Rounding,
    warehouse: Warehouse,
) -> Option<Operation> {
    let exact = exact_rounded(value, digits, rounding)?;
    let holds_38 = matches!(
        warehouse,
        Warehouse::Snowflake | Warehouse::Databricks | Warehouse::DuckDb
    );
    if !holds_38 || value.precision > MAX_PRECISION || exact.precision <= MAX_PRECISION {
        return None;
    }
    Some(Operation::Round {
        value,
        digits,
        rounding,
        result: DecimalType {
            precision: MAX_PRECISION,
            scale: exact.scale,
        },
        past: PastRounding::Error,
    })
}

/// The same calculation in the smallest type that holds every answer the operands' types allow, when that has at most 38 digits. BigQuery answers in 76 even for small numbers.
pub(crate) fn tightened(operation: Operation) -> Option<Operation> {
    if let Operation::Sign {
        value,
        result: SignType::Exact(NumberType::Decimal(_)),
    } = operation
    {
        return Some(Operation::Sign {
            value,
            result: SignType::Exact(NumberType::Decimal(ONE_DIGIT)),
        });
    }
    if let Operation::Round {
        value,
        digits,
        rounding,
        past: PastRounding::Error,
        ..
    } = operation
    {
        let result = exact_rounded(value, digits, rounding)?;
        return (result.precision <= MAX_PRECISION).then_some(Operation::Round {
            value,
            digits,
            rounding,
            result,
            past: PastRounding::Error,
        });
    }
    if let Operation::WholeDivide { .. } | Operation::Remainder { .. } = operation {
        return tightened_divide(operation);
    }
    if let Operation::Extreme { .. } = operation {
        return tightened_extreme(operation);
    }
    let Operation::Arithmetic {
        operator,
        left,
        right,
        result,
        steps,
    } = operation
    else {
        return None;
    };
    let exact = exact_result(operator, left, right)?;
    let scale = result.scale.min(exact.scale);
    let carried = u8::from(result.scale < exact.scale);
    let needed = whole(exact).checked_add(carried)?.min(whole(result));
    let precision = needed.checked_add(scale)?;
    (precision <= MAX_PRECISION).then_some(Operation::Arithmetic {
        operator,
        left,
        right,
        result: DecimalType { precision, scale },
        steps,
    })
}

/// A whole-number divide or a remainder in the smallest decimal that holds every answer, when it answers in a decimal of more digits.
fn tightened_divide(operation: Operation) -> Option<Operation> {
    let smaller = |result: NumberType, exact: DecimalType| {
        let NumberType::Decimal(wide) = result else {
            return None;
        };
        (exact.precision <= MAX_PRECISION && exact.precision < wide.precision)
            .then_some(NumberType::Decimal(exact))
    };
    match operation {
        Operation::WholeDivide {
            dividend,
            divisor,
            result,
            on_zero,
        } => Some(Operation::WholeDivide {
            dividend,
            divisor,
            result: smaller(
                result,
                exact_quotient(exact_decimal(dividend)?, exact_decimal(divisor)?)?,
            )?,
            on_zero,
        }),
        Operation::Remainder {
            dividend,
            divisor,
            result,
            sign,
            on_zero,
            fails,
        } => Some(Operation::Remainder {
            dividend,
            divisor,
            result: smaller(
                result,
                exact_remainder(exact_decimal(dividend)?, exact_decimal(divisor)?, sign)?,
            )?,
            sign,
            on_zero,
            fails,
        }),
        _ => None,
    }
}

/// A greatest or least in the smallest decimal that holds both sides, when its own is larger.
fn tightened_extreme(operation: Operation) -> Option<Operation> {
    let mut other = operation;
    let Operation::Extreme {
        value:
            ExtremeOf::Exact {
                left,
                right,
                result: NumberType::Decimal(result),
            },
        ..
    } = &mut other
    else {
        return None;
    };
    let every = exact_extreme(&[*left, *right])?;
    let smaller = every.scale <= result.scale && whole(every) <= whole(*result);
    if !smaller || every == *result {
        return None;
    }
    *result = every;
    Some(other)
}

/// Whether the answer's type has decimals no answer has, as BigQuery's fixed types do. Elsewhere they would take digits from the operation around it. A greatest or least never needs a larger type than its sides do.
pub(crate) fn wastes_digits(operation: Operation, warehouse: Warehouse) -> bool {
    if let Operation::Extreme { .. } = operation {
        return tightened_extreme(operation).is_some();
    }
    let Operation::Arithmetic {
        operator,
        left,
        right,
        result,
        ..
    } = operation
    else {
        return false;
    };
    warehouse != Warehouse::BigQuery
        && exact_result(operator, left, right).is_some_and(|exact| result.scale > exact.scale)
}

/// A decimal without its sign in the type `warehouse` really answers in, which the operation around it depends on. Every warehouse keeps the type, but Snowflake's has at least two digits before the point where 38 allow them, and it refuses some divides of an answer cast to fewer.
pub(crate) fn in_own_type(operation: Operation, warehouse: Warehouse) -> Operation {
    let Operation::Absolute { value, past, .. } = operation else {
        return operation;
    };
    let precision = if warehouse == Warehouse::Snowflake {
        let least = value.scale.saturating_add(LEAST_WHOLE).min(MAX_PRECISION);
        value.precision.max(least)
    } else {
        value.precision
    };
    Operation::Absolute {
        value,
        result: DecimalType {
            precision,
            scale: value.scale,
        },
        past,
    }
}

/// `operation` on the types its operands were written in, which are narrower where one was narrowed, and wider where a whole number was widened.
pub(crate) fn on_written_types(operation: Operation, operands: &[Node]) -> Operation {
    let written = |position: usize, declared: DecimalType| {
        operands
            .get(position)
            .and_then(written_type)
            .unwrap_or(declared)
    };
    let whole_written = |position: usize, declared: WholeType| {
        operands
            .get(position)
            .and_then(written_whole)
            .unwrap_or(declared)
    };
    let number_written = |position: usize, declared: NumberType| match declared {
        NumberType::Decimal(kind) => NumberType::Decimal(written(position, kind)),
        NumberType::Whole(kind) => NumberType::Whole(whole_written(position, kind)),
    };
    match operation {
        Operation::WholeDivide {
            dividend,
            divisor,
            result,
            on_zero,
        } => Operation::WholeDivide {
            dividend: number_written(0, dividend),
            divisor: number_written(1, divisor),
            result,
            on_zero,
        },
        Operation::Remainder {
            dividend,
            divisor,
            result,
            sign,
            on_zero,
            fails,
        } => Operation::Remainder {
            dividend: number_written(0, dividend),
            divisor: number_written(1, divisor),
            result,
            sign,
            on_zero,
            fails,
        },
        Operation::Extreme {
            pick,
            nulls,
            value:
                ExtremeOf::Exact {
                    left,
                    right,
                    result,
                },
        } => Operation::Extreme {
            pick,
            nulls,
            value: ExtremeOf::Exact {
                left: number_written(0, left),
                right: number_written(1, right),
                result,
            },
        },
        Operation::Arithmetic {
            operator,
            left,
            right,
            result,
            steps,
        } => Operation::Arithmetic {
            operator,
            left: written(0, left),
            right: written(1, right),
            result,
            steps,
        },
        Operation::ExactDivide {
            dividend,
            divisor,
            result,
            rounding,
            on_zero,
        } => Operation::ExactDivide {
            dividend: written(0, dividend),
            divisor: written(1, divisor),
            result,
            rounding,
            on_zero,
        },
        Operation::Negate { value, past } => Operation::Negate {
            value: written(0, value),
            past,
        },
        Operation::Absolute {
            value,
            result,
            past,
        } => Operation::Absolute {
            value: written(0, value),
            result,
            past,
        },
        Operation::WholeAbsolute { value, result } => {
            let held = whole_written(0, value);
            Operation::WholeAbsolute {
                value: held,
                result: if held == value { result } else { held },
            }
        }
        Operation::Sign {
            value: SignOf::Exact(kind),
            result,
        } => Operation::Sign {
            value: SignOf::Exact(number_written(0, kind)),
            result,
        },
        Operation::Round {
            value,
            digits,
            rounding,
            result,
            past,
        } => Operation::Round {
            value: written(0, value),
            digits,
            rounding,
            result,
            past,
        },
        Operation::WholeArithmetic {
            operator,
            left,
            right,
            result,
            past,
        } => Operation::WholeArithmetic {
            operator,
            left: whole_written(0, left),
            right: whole_written(1, right),
            result,
            past,
        },
        Operation::Common {
            of,
            left,
            right,
            result,
            past,
            fails,
        } => Operation::Common {
            of,
            left: whole_written(0, left),
            right: whole_written(1, right),
            result,
            past,
            fails,
        },
        Operation::Bucket {
            of: BucketOf::Exact { number, bounds },
            bounds: count,
            result,
        } => Operation::Bucket {
            of: BucketOf::Exact {
                number: number_written(0, number),
                bounds,
            },
            bounds: count,
            result,
        },
        Operation::WholeNegate {
            value,
            result,
            past,
        } => Operation::WholeNegate {
            value: whole_written(0, value),
            result,
            past,
        },
        Operation::WholeRound {
            value,
            digits,
            rounding,
            result,
            past,
        } => Operation::WholeRound {
            value: whole_written(0, value),
            digits,
            rounding,
            result,
            past,
        },
        Operation::WholeToDecimal { value, result } => Operation::WholeToDecimal {
            value: whole_written(0, value),
            result,
        },
        Operation::ToDecimal {
            value,
            result,
            null,
        } => Operation::ToDecimal {
            value: number_written(0, value),
            result,
            null,
        },
        Operation::ToWhole {
            value,
            result,
            past,
            null,
        } => Operation::ToWhole {
            value: number_written(0, value),
            result,
            past,
            null,
        },
        Operation::WholeWithin(_) | Operation::DecimalWithin { .. } => operation,
        Operation::WholeReplace {
            value,
            replaced,
            with,
        } => Operation::WholeReplace {
            value: whole_written(0, value),
            replaced,
            with,
        },
        Operation::WholeDigits {
            value,
            base,
            below_zero,
            letters,
            whole_groups_of,
        } => Operation::WholeDigits {
            value: whole_written(0, value),
            base,
            below_zero,
            letters,
            whole_groups_of,
        },
        Operation::WholePower {
            base,
            value,
            result,
        } => Operation::WholePower {
            base,
            value: whole_written(0, value),
            result,
        },
        Operation::CountBits {
            value,
            counted,
            result,
        } => {
            let held = whole_written(0, value);
            Operation::CountBits {
                value: held,
                counted: if held.signed {
                    counted
                } else {
                    counted.max(held.bits)
                },
                result,
            }
        }
        Operation::RoundQuotient { .. }
        | Operation::FloatArithmetic { .. }
        | Operation::FloatDivide { .. }
        | Operation::FloatRemainder { .. }
        | Operation::FloatNegate(_)
        | Operation::FloatAbsolute(_)
        | Operation::SquareRoot(_)
        | Operation::DecimalRoot { .. }
        | Operation::DecimalPower { .. }
        | Operation::Power(_)
        | Operation::Maths(_)
        | Operation::ListLength { .. }
        | Operation::ListProduct { .. }
        | Operation::FloatSign { .. }
        | Operation::Sign {
            value: SignOf::Float { .. },
            ..
        }
        | Operation::FloatCheck { .. }
        | Operation::TruthAsNumber(_)
        | Operation::FloatReplace { .. }
        | Operation::FloatRound { .. }
        | Operation::FloatRoundDecimals { .. }
        | Operation::FloatRoundTens { .. }
        | Operation::FloatToBigint { .. }
        | Operation::FloatToDecimal { .. }
        | Operation::ToFloat { .. }
        | Operation::Bucket { .. }
        | Operation::Extreme {
            value: ExtremeOf::Float { .. },
            ..
        }
        | Operation::SeededRandom(_)
        | Operation::MayHideFailure(_)
        | Operation::MayLoseZeroSign => operation,
    }
}

/// The type of an operation's answer. `None` for a column, a constant, or an answer without one type.
pub(crate) fn written_type(node: &Node) -> Option<DecimalType> {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return None;
    };
    match *operation {
        Operation::DecimalWithin { .. } => operands.first().and_then(written_type),
        Operation::Arithmetic { result, .. }
        | Operation::ExactDivide {
            result: DivideResult::Fixed(result),
            ..
        }
        | Operation::Absolute { result, .. }
        | Operation::Sign {
            result: SignType::Exact(NumberType::Decimal(result)),
            ..
        }
        | Operation::Round { result, .. }
        | Operation::RoundQuotient { result, .. }
        | Operation::WholeDivide {
            result: NumberType::Decimal(result),
            ..
        }
        | Operation::Extreme {
            value:
                ExtremeOf::Exact {
                    result: NumberType::Decimal(result),
                    ..
                },
            ..
        }
        | Operation::Remainder {
            result: NumberType::Decimal(result),
            ..
        }
        | Operation::WholeToDecimal { result, .. }
        | Operation::ToDecimal { result, .. }
        | Operation::FloatToDecimal { result } => Some(result),
        Operation::Negate { value, .. } => Some(value),
        Operation::ExactDivide { .. }
        | Operation::WholeDivide { .. }
        | Operation::Remainder { .. }
        | Operation::WholeArithmetic { .. }
        | Operation::WholeNegate { .. }
        | Operation::WholeRound { .. }
        | Operation::WholePower { .. }
        | Operation::CountBits { .. }
        | Operation::WholeDigits { .. }
        | Operation::WholeReplace { .. }
        | Operation::ToWhole { .. }
        | Operation::WholeWithin(_)
        | Operation::Bucket { .. }
        | Operation::Common { .. }
        | Operation::FloatArithmetic { .. }
        | Operation::FloatDivide { .. }
        | Operation::FloatRemainder { .. }
        | Operation::FloatNegate(_)
        | Operation::FloatAbsolute(_)
        | Operation::SquareRoot(_)
        | Operation::DecimalRoot { .. }
        | Operation::DecimalPower { .. }
        | Operation::Power(_)
        | Operation::Maths(_)
        | Operation::ListLength { .. }
        | Operation::ListProduct { .. }
        | Operation::FloatSign { .. }
        | Operation::Sign { .. }
        | Operation::WholeAbsolute { .. }
        | Operation::FloatCheck { .. }
        | Operation::TruthAsNumber(_)
        | Operation::FloatReplace { .. }
        | Operation::FloatRound { .. }
        | Operation::FloatRoundDecimals { .. }
        | Operation::FloatRoundTens { .. }
        | Operation::FloatToBigint { .. }
        | Operation::Extreme { .. }
        | Operation::ToFloat { .. }
        | Operation::SeededRandom(_)
        | Operation::MayHideFailure(_)
        | Operation::MayLoseZeroSign => None,
    }
}

/// The type of a rounded whole number, or of its size without a sign. Nothing else widens one.
fn written_whole(node: &Node) -> Option<WholeType> {
    match node {
        Node::Operation {
            operation:
                Operation::WholeRound { result, .. } | Operation::WholeAbsolute { result, .. },
            ..
        } => Some(*result),
        _ => None,
    }
}

fn whole(kind: DecimalType) -> u8 {
    kind.precision.saturating_sub(kind.scale)
}
