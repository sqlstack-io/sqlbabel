//! `whole_function`: BigQuery's SQL for the functions of whole numbers alone, and for a bucket number.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::replaced_whole::replaced_whole;
use sqlbabel_tree::operations::main::sql::whole_within::whole_within;
use sqlbabel_tree::operations::models::{CastNull, Operation, PastType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::bucket::bucket;
use crate::recipes::_helpers::functions::count_bits::count_bits;
use crate::recipes::_helpers::functions::to_whole::to_whole;
use crate::recipes::_helpers::functions::whole_digits::whole_digits;
use crate::recipes::_helpers::numbers::safe::{safe_arithmetic, safe_negate};
use crate::recipes::_helpers::numbers::whole::{to_decimal, whole_absolute};

/// The size without a sign, a count of the 1 bits, a bucket number, or an answer that is NULL when it is too large. `None` for any other operation.
pub(crate) fn whole_function(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::WholeAbsolute { value, result } => whole_absolute(value, result),
        Operation::Bucket { .. } => bucket(operation),
        Operation::CountBits {
            value,
            counted,
            result,
        } => count_bits(value, counted, result),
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
        Operation::WholeDigits { .. } => whole_digits(operation),
        Operation::WholeReplace { replaced, with, .. } => Some(replaced_whole(replaced, with)),
        Operation::WholeWithin(kind) => {
            whole_within(kind, [true, true], filled("ERROR('number out of range')"))
                .map(with_long_numbers)
        }
        Operation::DecimalWithin(kind) => Some(vec![
            Piece::Sql("CASE WHEN ABS("),
            Piece::Operand(0),
            Piece::Sql(") >= BIGNUMERIC '"),
            Piece::Number(10u128.checked_pow(kind.precision.checked_sub(kind.scale)?.into())?),
            Piece::Sql("' THEN ERROR('number out of range') ELSE "),
            Piece::Operand(0),
            Piece::Sql(" END"),
        ]),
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

/// BigQuery reads bare digits as an INT64, and fails on more than one holds. A longer number is written as a BIGNUMERIC.
pub(crate) fn with_long_numbers(pieces: Vec<Piece>) -> Vec<Piece> {
    pieces
        .into_iter()
        .flat_map(|piece| match piece {
            Piece::Number(number) if i64::try_from(number).is_err() => {
                vec![Piece::Sql("BIGNUMERIC '"), piece, Piece::Sql("'")]
            }
            _ => vec![piece],
        })
        .collect()
}
