//! `whole_function`: Snowflake's SQL for the functions of whole numbers alone, and for a bucket number.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::replaced_whole::replaced_whole;
use sqlbabel_tree::operations::main::sql::whole_within::whole_within;
use sqlbabel_tree::operations::models::{
    CastNull, CommonFails, DecimalEnd, DecimalType, Operation, PastType,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::bucket::bucket;
use crate::recipes::_helpers::functions::count_bits::count_bits;
use crate::recipes::_helpers::functions::gcd_lcm::gcd_lcm;
use crate::recipes::_helpers::functions::to_whole::to_whole;
use crate::recipes::_helpers::functions::whole_digits::whole_digits;
use crate::recipes::_helpers::functions::whole_power::whole_power;
use crate::recipes::_helpers::numbers::safe::{safe_arithmetic, safe_negate};
use crate::recipes::_helpers::numbers::whole::{to_decimal, whole_absolute};
use crate::recipes::main::column_type::column_type;

/// The size without a sign, a count of the 1 bits, a whole power, a bucket number, a greatest common divisor or lowest common multiple, or an answer that is NULL when it is too large. `None` for any other operation.
pub(crate) fn whole_function(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::Bucket { .. } => bucket(operation),
        Operation::WholeAbsolute { value, .. } => whole_absolute(value),
        Operation::CountBits { value, counted, .. } => count_bits(value, counted),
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
        Operation::DecimalWithin {
            kind,
            end: DecimalEnd::Digits,
        } => decimal_within(kind),
        Operation::WholeWithin(kind) => {
            column_type(kind)?;
            whole_within(
                kind,
                [true, true],
                filled("CAST('number out of range' AS NUMBER(38, 0))"),
            )
        }
        Operation::ToWhole {
            value,
            result,
            past,
            null: CastNull::Null,
        } => to_whole(value, result, past),
        Operation::ToDecimal {
            value,
            result,
            null: CastNull::Null,
        } => to_decimal(value, result),
        _ => None,
    }
}

/// The operand, or a failure past `kind`. It is compared with the largest number of the type, because Snowflake cannot line up one more digit with its decimals.
fn decimal_within(kind: DecimalType) -> Option<Vec<Piece>> {
    let nines = |digits: u8| 10u128.checked_pow(digits.into())?.checked_sub(1);
    let mut pieces = vec![
        Piece::Sql("CASE WHEN ABS("),
        Piece::Operand(0),
        Piece::Sql(") > "),
        Piece::Number(nines(kind.precision.checked_sub(kind.scale)?)?),
    ];
    if kind.scale > 0 {
        pieces.extend([Piece::Sql("."), Piece::Number(nines(kind.scale)?)]);
    }
    pieces.extend([
        Piece::Sql(" THEN CAST('number out of range' AS NUMBER(38, "),
        Piece::Number(kind.scale.into()),
        Piece::Sql(")) ELSE "),
        Piece::Operand(0),
        Piece::Sql(" END"),
    ]);
    Some(pieces)
}
