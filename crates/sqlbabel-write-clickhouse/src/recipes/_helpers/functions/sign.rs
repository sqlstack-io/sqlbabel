//! `sign`: ClickHouse's SQL for whether a number is below zero, zero or above it.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{
    FloatWidth, NanSign, NumberType, Operation, SignOf, SignType, WholeType, ZeroSign,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::name;

/// What `sign` gives.
const OWN: WholeType = WholeType {
    bits: 8,
    signed: true,
};

/// The sign of a number, in the type `operation` asks for.
pub(crate) fn sign(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::Sign { value, result } => typed_sign(value, result),
        Operation::FloatSign { width, zero } => Some(float_sign(width, zero)),
        _ => None,
    }
}

/// `sign` gives an Int8 for everything, and 1 for NaN.
fn typed_sign(value: SignOf, result: SignType) -> Option<Vec<Piece>> {
    let plain = filled(match value {
        SignOf::Float {
            nan: NanSign::Zero, ..
        } => "sign(CASE WHEN isNaN(#) THEN 0 ELSE # END)",
        SignOf::Exact(_)
        | SignOf::Float {
            nan: NanSign::One, ..
        } => "sign(#)",
    });
    let (open, close) = match result {
        SignType::Exact(NumberType::Whole(OWN)) => return Some(plain),
        SignType::Exact(NumberType::Whole(whole)) => (
            "CAST(",
            vec![
                Piece::Sql(", '"),
                Piece::Sql(name(whole)?),
                Piece::Sql("')"),
            ],
        ),
        SignType::Exact(NumberType::Decimal(decimal)) => (
            "CAST(",
            vec![
                Piece::Sql(", 'Nullable(Decimal("),
                Piece::Number(decimal.precision.into()),
                Piece::Sql(","),
                Piece::Number(decimal.scale.into()),
                Piece::Sql("))')"),
            ],
        ),
        SignType::Double => ("toFloat64(", vec![Piece::Sql(")")]),
    };
    let mut pieces = vec![Piece::Sql(open)];
    pieces.extend(plain);
    pieces.extend(close);
    Some(pieces)
}

/// NaN and -0 are written out. A 32-bit number would make the answer 32-bit too.
fn float_sign(width: FloatWidth, zero: ZeroSign) -> Vec<Piece> {
    filled(match (width, zero) {
        (FloatWidth::Double, ZeroSign::Kept) => {
            "CASE WHEN # = 0 OR isNaN(#) THEN # ELSE sign(#) END"
        }
        (FloatWidth::Double, ZeroSign::Dropped) => "CASE WHEN isNaN(#) THEN # ELSE sign(#) END",
        (FloatWidth::Single, ZeroSign::Kept) => {
            "toFloat64(CASE WHEN # = 0 OR isNaN(#) THEN # ELSE sign(#) END)"
        }
        (FloatWidth::Single, ZeroSign::Dropped) => {
            "toFloat64(CASE WHEN isNaN(#) THEN # ELSE sign(#) END)"
        }
    })
}
