//! `whole_function`: PostgreSQL's SQL for the functions of whole numbers alone, and for a bucket number.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::replaced_whole::replaced_whole;
use sqlbabel_tree::operations::main::sql::whole_within::whole_within;
use sqlbabel_tree::operations::models::{
    CastNull, CommonFails, DecimalEnd, NumberType, Operation, PastType,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::bucket::bucket;
use crate::recipes::_helpers::functions::count_bits::count_bits;
use crate::recipes::_helpers::functions::gcd_lcm::gcd_lcm;
use crate::recipes::_helpers::functions::to_whole::to_whole;
use crate::recipes::_helpers::functions::whole_digits::whole_digits;
use crate::recipes::_helpers::functions::whole_power::whole_power;
use crate::recipes::_helpers::numbers::safe::{safe_arithmetic, safe_negate};
use crate::recipes::_helpers::numbers::whole::{cast, to_decimal, whole_absolute};
use crate::recipes::main::column_type::column_type;

/// A number too large for every type once it is cast to one. PostgreSQL has no function that fails, and works out ahead a failure without an operand in it.
pub(crate) const PAST_ANY_TYPE: &str = "CAST(# AS NUMERIC) * 1e90";

/// The size without a sign, a count of the 1 bits, a whole power, a bucket number, a greatest common divisor or lowest common multiple, or an answer that is NULL when it is too large. `None` for any other operation.
pub(crate) fn whole_function(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::WholeAbsolute { value, result } => whole_absolute(value, result),
        Operation::Bucket { .. } => bucket(operation),
        Operation::CountBits {
            value,
            counted,
            result,
        } => count_bits(value, counted, result),
        Operation::Common {
            of,
            left,
            right,
            result,
            past: PastType::Error,
            fails: CommonFails::Never,
        } => gcd_lcm(of, left, right, result),
        Operation::WholeArithmetic {
            operator,
            left,
            right,
            result,
            past: PastType::Null,
        } => safe_arithmetic(operator, left, right, result),
        Operation::WholeNegate {
            value,
            result,
            past: PastType::Null,
        } => safe_negate(value, result),
        Operation::WholePower {
            base,
            value,
            result,
        } => whole_power(base, value, result),
        Operation::WholeDigits { .. } => whole_digits(operation),
        Operation::WholeReplace { replaced, with, .. } => Some(replaced_whole(replaced, with)),
        Operation::WholeWithin(kind) => whole_within(
            kind,
            [true, true],
            cast(filled(PAST_ANY_TYPE), column_type(kind)?)?,
        ),
        Operation::ToWhole {
            value,
            result,
            past,
            null: CastNull::Null,
        } => to_whole(value, result, past),
        Operation::DecimalWithin {
            kind,
            end: DecimalEnd::Digits,
        } => cast(vec![Piece::Operand(0)], NumberType::Decimal(kind)),
        Operation::ToDecimal {
            value,
            result,
            null: CastNull::Null,
        } => to_decimal(value, result),
        _ => None,
    }
}
