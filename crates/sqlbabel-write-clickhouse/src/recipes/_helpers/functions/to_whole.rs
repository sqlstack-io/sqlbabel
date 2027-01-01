//! `to_whole`: ClickHouse's SQL for a number cast to a whole-number type.

use sqlbabel_tree::operations::models::{CastNull, NumberType, PastType, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::{accurate_cast, name};

/// What every decimal of up to 76 digits fits.
const LARGEST: WholeType = WholeType {
    bits: 256,
    signed: true,
};

/// `accurateCast` fails past the type, `accurateCastOrNull` gives NULL, and `CAST` wraps round. `accurateCastOrNull` fails all the same for a decimal, so that is made a whole number first. A cast to a type that is not `Nullable` fails on NULL, and `CAST` of a decimal on a number hidden under one.
pub(crate) fn to_whole(
    value: NumberType,
    result: WholeType,
    past: PastType,
    null: CastNull,
) -> Option<Vec<Piece>> {
    let operand = vec![Piece::Operand(0)];
    let is_decimal = matches!(value, NumberType::Decimal(_));
    match (past, null) {
        (PastType::Error, CastNull::Null) => accurate_cast(operand, result),
        (PastType::Error, CastNull::Error) => called("accurateCast(", operand, plain_name(result)?),
        (PastType::Error, CastNull::NullOrError) if is_decimal => {
            called("CAST(", operand, name(result)?)
        }
        (PastType::Null, CastNull::Null) if is_decimal => called(
            "accurateCastOrNull(",
            called("CAST(", operand, name(LARGEST)?)?,
            name(result)?,
        ),
        (PastType::Null, CastNull::Null) => called("accurateCastOrNull(", operand, name(result)?),
        (_, CastNull::NullOrError) | (PastType::Null, CastNull::Error) => None,
        (PastType::Wraps, _) if is_decimal => None,
        (PastType::Wraps, CastNull::Null) => called("CAST(", operand, name(result)?),
        (PastType::Wraps, CastNull::Error) => called("CAST(", operand, plain_name(result)?),
    }
}

fn called(function: &'static str, value: Vec<Piece>, kind: &'static str) -> Option<Vec<Piece>> {
    let mut pieces = vec![Piece::Sql(function)];
    pieces.extend(value);
    pieces.extend([Piece::Sql(", '"), Piece::Sql(kind), Piece::Sql("')")]);
    Some(pieces)
}

/// The type's name without `Nullable`.
fn plain_name(kind: WholeType) -> Option<&'static str> {
    name(kind)?.strip_prefix("Nullable(")?.strip_suffix(")")
}
