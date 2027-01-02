//! `quotient_once`: a PostgreSQL divide and the rounding around it as one exact rounding.

use crate::operations::main::exact::exact_rounded::exact_rounded;
use crate::operations::models::{DecimalType, DivideResult, Operation, PastRounding, Rounding};

/// The operations that round the exact quotient of `divide` once, the first one first, and the type of the answer. Halves away from zero and toward zero, the divide is rounded that way itself. Down and up, it first keeps enough decimals for a quotient beside a whole number to stay beside it, and is then rounded to a whole number. `None` for any other operation.
pub fn quotient_once(
    divide: Operation,
    digits: u8,
    rounding: Rounding,
) -> Option<(Vec<Operation>, DecimalType)> {
    let Operation::ExactDivide {
        dividend,
        divisor,
        result: DivideResult::NumericQuotientScale,
        on_zero,
        ..
    } = divide
    else {
        return None;
    };
    let is_split = matches!(rounding, Rounding::Down | Rounding::Up);
    let (scale, first) = if is_split {
        let more = dividend.scale.saturating_sub(divisor.scale);
        (
            divisor.precision.checked_add(more)?,
            Rounding::HalfAwayFromZero,
        )
    } else {
        (digits, rounding)
    };
    let whole = dividend.precision.checked_sub(dividend.scale)?;
    let precision = [divisor.scale, scale, 1]
        .into_iter()
        .try_fold(whole, u8::checked_add)?;
    let value = DecimalType { precision, scale };
    let once = Operation::ExactDivide {
        dividend,
        divisor,
        result: DivideResult::Fixed(value),
        rounding: first,
        on_zero,
    };
    if !is_split {
        return Some((vec![once], value));
    }
    let Ok(digits) = i8::try_from(digits) else {
        return None;
    };
    let result = exact_rounded(value, digits, rounding)?;
    let round = Operation::Round {
        value,
        digits,
        rounding,
        result,
        past: PastRounding::Error,
    };
    Some((vec![once, round], result))
}
