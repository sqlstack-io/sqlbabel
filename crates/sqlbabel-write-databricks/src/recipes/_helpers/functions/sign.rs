//! `sign`: Databricks's SQL for whether a number is below zero, zero or above it.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{
    FloatWidth, NanSign, NumberType, Operation, SignOf, SignType, ZeroSign,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::main::column_type::column_type;

/// The most digits a decimal holds.
const MAX_PRECISION: u8 = 38;

/// Databricks's SQL for the sign of any number.
pub(crate) fn sign(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::Sign { value, result } => exact_sign(value, result),
        Operation::FloatSign { width, zero } => Some(float_sign(width, zero)),
        _ => None,
    }
}

/// `SIGN` gives a DOUBLE for everything. NaN gives NaN, and -0 gives -0, which adding 0 drops.
fn exact_sign(value: SignOf, result: SignType) -> Option<Vec<Piece>> {
    if matches!(result, SignType::Exact(NumberType::Decimal(kind)) if kind.precision > MAX_PRECISION)
    {
        return None;
    }
    let (text, is_float) = match value {
        SignOf::Exact(_) => ("SIGN(#)", false),
        SignOf::Float {
            nan: NanSign::Zero, ..
        } => ("SIGN(NANVL(#, 0))", true),
        SignOf::Float {
            nan: NanSign::One, ..
        } => ("SIGN(NANVL(#, 1))", true),
    };
    let mut pieces = filled(text);
    match result {
        SignType::Double => {
            if is_float {
                pieces.push(Piece::Sql(" + 0"));
            }
            Some(pieces)
        }
        SignType::Exact(NumberType::Whole(whole)) => cast(pieces, column_type(whole)?),
        SignType::Exact(decimal @ NumberType::Decimal(_)) => cast(pieces, decimal),
    }
}

/// `SIGN` keeps NaN and the sign of zero.
fn float_sign(_: FloatWidth, zero: ZeroSign) -> Vec<Piece> {
    filled(match zero {
        ZeroSign::Kept => "SIGN(#)",
        ZeroSign::Dropped => "SIGN(#) + 0",
    })
}
