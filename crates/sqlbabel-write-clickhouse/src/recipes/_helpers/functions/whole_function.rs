//! `whole_function`: ClickHouse's SQL for the functions of whole numbers alone, and for a bucket number.

use sqlbabel_tree::operations::main::sql::replaced_whole::replaced_whole;
use sqlbabel_tree::operations::models::{DecimalEnd, DecimalType, Operation};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::bucket::bucket;
use crate::recipes::_helpers::functions::count_bits::count_bits;
use crate::recipes::_helpers::functions::gcd_lcm::gcd_lcm;
use crate::recipes::_helpers::functions::to_whole::to_whole;
use crate::recipes::_helpers::functions::whole_digits::whole_digits;
use crate::recipes::_helpers::functions::whole_power::whole_power;

/// A bucket number, a count of the 1 bits, a whole power, a greatest common divisor or lowest common multiple, digits in another base, or a number that takes the place of another. `None` for any other operation.
pub(crate) fn whole_function(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::Bucket { .. } => bucket(operation),
        Operation::CountBits {
            value,
            counted,
            result,
        } => count_bits(value, counted, result),
        Operation::Common { .. } => gcd_lcm(operation),
        Operation::WholePower {
            base,
            value,
            result,
        } => whole_power(base, value, result),
        Operation::WholeDigits { .. } => whole_digits(operation),
        Operation::WholeReplace { replaced, with, .. } => Some(replaced_whole(replaced, with)),
        Operation::DecimalWithin {
            kind,
            end: DecimalEnd::Digits,
        } => decimal_within(kind),
        Operation::ToWhole {
            value,
            result,
            past,
            null,
        } => to_whole(value, result, past, null),
        _ => None,
    }
}

/// The operand, or a failure past `kind`. Its size is taken in 256 bits, because the lowest number of 128 bits has no opposite there.
fn decimal_within(kind: DecimalType) -> Option<Vec<Piece>> {
    Some(vec![
        Piece::Sql("if(throwIf(ifNull(abs(toDecimal256("),
        Piece::Operand(0),
        Piece::Sql(", "),
        Piece::Number(kind.scale.into()),
        Piece::Sql(")) >= toDecimal256('"),
        Piece::Number(10u128.checked_pow(kind.precision.checked_sub(kind.scale)?.into())?),
        Piece::Sql("', 0), 0), 'number out of range') = 0, "),
        Piece::Operand(0),
        Piece::Sql(", NULL)"),
    ])
}
