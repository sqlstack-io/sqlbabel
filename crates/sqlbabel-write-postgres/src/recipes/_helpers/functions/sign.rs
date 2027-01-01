//! `sign`: PostgreSQL's SQL for whether a number is below zero, zero or above it.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{
    FloatWidth, NanSign, NumberType, Operation, SignOf, SignType, ZeroSign,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::main::column_type::column_type;

/// PostgreSQL's SQL for the sign of any number.
pub(crate) fn sign(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::Sign { value, result } => exact_sign(value, result),
        Operation::FloatSign { width, zero } => Some(float_sign(width, zero)),
        _ => None,
    }
}

/// `SIGN` gives a numeric without decimals for a numeric, and a 64-bit number for anything else, where NaN gives 0.
fn exact_sign(value: SignOf, result: SignType) -> Option<Vec<Piece>> {
    let is_numeric = match value {
        SignOf::Exact(NumberType::Decimal(_)) => true,
        SignOf::Exact(NumberType::Whole(whole)) => {
            matches!(column_type(whole)?, NumberType::Decimal(_))
        }
        SignOf::Float { .. } => false,
    };
    let plain = filled(match value {
        SignOf::Float {
            nan: NanSign::One, ..
        } => "CASE WHEN # = 'NaN' THEN 1 ELSE SIGN(#) END",
        SignOf::Exact(_)
        | SignOf::Float {
            nan: NanSign::Zero, ..
        } => "SIGN(#)",
    });
    match result {
        SignType::Double if is_numeric => {
            let mut pieces = vec![Piece::Sql("CAST(")];
            pieces.extend(plain);
            pieces.push(Piece::Sql(" AS float8)"));
            Some(pieces)
        }
        SignType::Double => Some(plain),
        SignType::Exact(NumberType::Whole(whole)) => cast(plain, column_type(whole)?),
        SignType::Exact(decimal @ NumberType::Decimal(_)) => cast(plain, decimal),
    }
}

/// `SIGN` gives 0 for NaN and for -0, so both are written out.
fn float_sign(_: FloatWidth, zero: ZeroSign) -> Vec<Piece> {
    filled(match zero {
        ZeroSign::Kept => "CASE WHEN # = 0 OR # = 'NaN' THEN # ELSE SIGN(#) END",
        ZeroSign::Dropped => "CASE WHEN # = 'NaN' THEN # ELSE SIGN(#) END",
    })
}
