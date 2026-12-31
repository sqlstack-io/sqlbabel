//! `sign`: BigQuery's SQL for whether a number is below zero, zero or above it.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{
    FloatWidth, NanSign, NumberType, Operation, SignOf, SignType, ZeroSign,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::_helpers::operators::exact_divide::fits_numeric;
use crate::recipes::main::column_type::column_type;

/// BigQuery's SQL for the sign of any number.
pub(crate) fn sign(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::Sign { value, result } => exact_sign(value, result),
        Operation::FloatSign { width, zero } => Some(float_sign(width, zero)),
        _ => None,
    }
}

/// `SIGN` keeps the type of what it is given. NaN gives NaN, so another number is put in its place.
fn exact_sign(value: SignOf, result: SignType) -> Option<Vec<Piece>> {
    let (text, own) = match value {
        SignOf::Exact(NumberType::Whole(whole)) => ("SIGN(#)", Some(column_type(whole)?)),
        SignOf::Exact(decimal @ NumberType::Decimal(_)) => ("SIGN(#)", Some(decimal)),
        SignOf::Float {
            nan: NanSign::Zero, ..
        } => ("SIGN(IF(IS_NAN(#), 0, #))", None),
        SignOf::Float {
            nan: NanSign::One, ..
        } => ("SIGN(IF(IS_NAN(#), 1, #))", None),
    };
    let plain = filled(text);
    let wanted = match result {
        SignType::Double if own.is_none() => return Some(plain),
        SignType::Double => {
            let mut pieces = vec![Piece::Sql("CAST(")];
            pieces.extend(plain);
            pieces.push(Piece::Sql(" AS FLOAT64)"));
            return Some(pieces);
        }
        SignType::Exact(NumberType::Whole(whole)) => column_type(whole)?,
        SignType::Exact(decimal @ NumberType::Decimal(_)) => decimal,
    };
    if own.is_some_and(|own| is_one_type(own, wanted)) {
        return Some(plain);
    }
    cast(plain, wanted)
}

/// `SIGN` keeps NaN and gives 0 for -0.
fn float_sign(_: FloatWidth, zero: ZeroSign) -> Vec<Piece> {
    filled(match zero {
        ZeroSign::Kept => "IF(# = 0, #, SIGN(#))",
        ZeroSign::Dropped => "SIGN(#)",
    })
}

/// Whether BigQuery keeps both in the same type: INT64, NUMERIC or BIGNUMERIC.
fn is_one_type(left: NumberType, right: NumberType) -> bool {
    match (left, right) {
        (NumberType::Whole(_), NumberType::Whole(_)) => true,
        (NumberType::Decimal(left), NumberType::Decimal(right)) => {
            fits_numeric(left) == fits_numeric(right)
        }
        _ => false,
    }
}
