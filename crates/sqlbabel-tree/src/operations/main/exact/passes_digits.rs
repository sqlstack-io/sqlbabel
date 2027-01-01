//! `passes_digits`: whether a calculation with decimals can have more digits before the point than its type.

use crate::operations::main::exact::exact_result::exact_result;
use crate::operations::main::exact::exact_rounded::exact_rounded;
use crate::operations::models::{DecimalType, Operation};

/// Whether the types of an add, a subtract, a multiply or a rounding allow such an answer. Never for any other operation.
pub fn passes_digits(operation: Operation) -> bool {
    let whole = |kind: DecimalType| kind.precision.saturating_sub(kind.scale);
    match operation {
        Operation::Arithmetic {
            operator,
            left,
            right,
            result,
            ..
        } => exact_result(operator, left, right).is_none_or(|exact| {
            let carried = u8::from(result.scale < exact.scale);
            whole(exact).saturating_add(carried) > whole(result)
        }),
        Operation::Round {
            value,
            digits,
            rounding,
            result,
            ..
        } => {
            exact_rounded(value, digits, rounding).is_none_or(|exact| whole(exact) > whole(result))
        }
        _ => false,
    }
}
