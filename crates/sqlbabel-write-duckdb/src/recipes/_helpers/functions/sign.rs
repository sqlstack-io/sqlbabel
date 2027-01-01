//! `sign`: DuckDB's SQL for whether a number is below zero, zero or above it.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{
    FloatWidth, NanSign, NumberType, Operation, SignOf, SignType, WholeType, ZeroSign,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;

/// The most digits a decimal holds.
const MAX_PRECISION: u8 = 38;
/// What `sign` gives.
const OWN: WholeType = WholeType {
    bits: 8,
    signed: true,
};

/// DuckDB's SQL for the sign of any number.
pub(crate) fn sign(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::Sign { value, result } => exact_sign(value, result),
        Operation::FloatSign { width, zero } => Some(float_sign(width, zero)),
        _ => None,
    }
}

/// `sign` gives a TINYINT for everything, and 0 for NaN.
fn exact_sign(value: SignOf, result: SignType) -> Option<Vec<Piece>> {
    if matches!(result, SignType::Exact(NumberType::Decimal(kind)) if kind.precision > MAX_PRECISION)
    {
        return None;
    }
    let plain = filled(match value {
        SignOf::Float {
            nan: NanSign::One, ..
        } => "sign(CASE WHEN isnan(#) THEN 1 ELSE # END)",
        SignOf::Exact(_)
        | SignOf::Float {
            nan: NanSign::Zero, ..
        } => "sign(#)",
    });
    let close = match result {
        SignType::Exact(NumberType::Whole(OWN)) => return Some(plain),
        SignType::Exact(NumberType::Whole(whole)) => return cast(plain, whole),
        SignType::Exact(NumberType::Decimal(decimal)) => vec![
            Piece::Sql(" AS DECIMAL("),
            Piece::Number(decimal.precision.into()),
            Piece::Sql(","),
            Piece::Number(decimal.scale.into()),
            Piece::Sql("))"),
        ],
        SignType::Double => vec![Piece::Sql(" AS DOUBLE)")],
    };
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(plain);
    pieces.extend(close);
    Some(pieces)
}

/// NaN and -0 are written out. A 32-bit number would make the answer 32-bit too.
fn float_sign(width: FloatWidth, zero: ZeroSign) -> Vec<Piece> {
    filled(match (width, zero) {
        (FloatWidth::Double, ZeroSign::Kept) => {
            "CASE WHEN # = 0 OR isnan(#) THEN # ELSE sign(#) END"
        }
        (FloatWidth::Double, ZeroSign::Dropped) => "CASE WHEN isnan(#) THEN # ELSE sign(#) END",
        (FloatWidth::Single, ZeroSign::Kept) => {
            "CAST(CASE WHEN # = 0 OR isnan(#) THEN # ELSE sign(#) END AS DOUBLE)"
        }
        (FloatWidth::Single, ZeroSign::Dropped) => {
            "CAST(CASE WHEN isnan(#) THEN # ELSE sign(#) END AS DOUBLE)"
        }
    })
}
