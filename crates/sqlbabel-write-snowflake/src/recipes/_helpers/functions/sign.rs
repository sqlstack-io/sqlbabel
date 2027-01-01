//! `sign`: Snowflake's SQL for whether a number is below zero, zero or above it.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{
    DecimalType, FloatWidth, NanSign, NumberType, SignOf, SignType, ZeroSign,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::main::column_type::column_type;

/// The most digits a decimal holds.
const MAX_PRECISION: u8 = 38;

/// `SIGN` gives NUMBER(2,0) for a number and floating point for a floating-point one, where NaN gives 0. A number without decimals needs no other size.
pub(crate) fn sign(value: SignOf, result: SignType) -> Option<Vec<Piece>> {
    if matches!(result, SignType::Exact(NumberType::Decimal(kind)) if kind.precision > MAX_PRECISION)
    {
        return None;
    }
    let (text, is_float) = match value {
        SignOf::Exact(_) => ("SIGN(#)", false),
        SignOf::Float {
            nan: NanSign::Zero, ..
        } => ("SIGN(#)", true),
        SignOf::Float {
            nan: NanSign::One, ..
        } => ("CASE WHEN # = 'NaN' THEN 1 ELSE SIGN(#) END", true),
    };
    let plain = filled(text);
    match (result, is_float) {
        (SignType::Double, true) | (SignType::Exact(_), false) => Some(plain),
        (SignType::Double, false) => {
            let mut pieces = vec![Piece::Sql("CAST(")];
            pieces.extend(plain);
            pieces.push(Piece::Sql(" AS FLOAT)"));
            Some(pieces)
        }
        (SignType::Exact(kind), true) => {
            let DecimalType { precision, scale } = stored(kind)?;
            let mut pieces = vec![Piece::Sql("CAST(")];
            pieces.extend(plain);
            pieces.extend([
                Piece::Sql(" AS NUMBER("),
                Piece::Number(precision.into()),
                Piece::Sql(","),
                Piece::Number(scale.into()),
                Piece::Sql("))"),
            ]);
            Some(pieces)
        }
    }
}

/// `SIGN` gives 0 for NaN and for -0, so both are written out.
pub(crate) fn float_sign(_: FloatWidth, zero: ZeroSign) -> Vec<Piece> {
    filled(match zero {
        ZeroSign::Kept => "CASE WHEN # = 0 OR # = 'NaN' THEN # ELSE SIGN(#) END",
        ZeroSign::Dropped => "CASE WHEN # = 'NaN' THEN # ELSE SIGN(#) END",
    })
}

fn stored(kind: NumberType) -> Option<DecimalType> {
    let kind = match kind {
        NumberType::Decimal(decimal) => return Some(decimal),
        NumberType::Whole(whole) => column_type(whole)?,
    };
    match kind {
        NumberType::Decimal(decimal) => Some(decimal),
        NumberType::Whole(_) => None,
    }
}
