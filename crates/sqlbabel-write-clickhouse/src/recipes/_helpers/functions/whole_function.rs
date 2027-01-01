//! `whole_function`: ClickHouse's SQL for the functions of whole numbers alone, and for a bucket number.

use sqlbabel_tree::operations::main::sql::replaced_whole::replaced_whole;
use sqlbabel_tree::operations::models::Operation;
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::bucket::bucket;
use crate::recipes::_helpers::functions::count_bits::count_bits;
use crate::recipes::_helpers::functions::gcd_lcm::gcd_lcm;
use crate::recipes::_helpers::functions::to_whole::to_whole;
use crate::recipes::_helpers::functions::whole_digits::whole_digits;

/// A bucket number, a count of the 1 bits, a greatest common divisor or lowest common multiple, digits in another base, or a number that takes the place of another. `None` for any other operation.
pub(crate) fn whole_function(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::Bucket { .. } => bucket(operation),
        Operation::CountBits {
            value,
            counted,
            result,
        } => count_bits(value, counted, result),
        Operation::Common { .. } => gcd_lcm(operation),
        Operation::WholeDigits { .. } => whole_digits(operation),
        Operation::WholeReplace { replaced, with, .. } => Some(replaced_whole(replaced, with)),
        Operation::ToWhole {
            value,
            result,
            past,
            null,
        } => to_whole(value, result, past, null),
        _ => None,
    }
}
