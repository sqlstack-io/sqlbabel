//! `gcd_lcm`: Databricks's SQL for the greatest common divisor and the lowest common multiple.

use sqlbabel_tree::operations::main::exact::digits_of_whole::digits_of_whole;
use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{CommonOf, DecimalType, NumberType, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::main::column_type::column_type;

/// The most digits a Databricks decimal holds.
const MAX_PRECISION: u8 = 38;

/// Databricks has neither, so `aggregate` works out Euclid's method: the pair becomes the second number and the remainder until that is zero. A multiple keeps both numbers beside the pair, and divides one by the answer before it multiplies, so no step is larger than the multiple. Adding the second number, which is zero by then, keeps a NULL.
pub(crate) fn gcd_lcm(
    of: CommonOf,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<Vec<Piece>> {
    column_type(left)?;
    column_type(right)?;
    let wanted = wanted(of, left, right, result)?;
    let mut pieces = vec![
        Piece::Sql("aggregate(sequence(1, "),
        steps(left.bits.max(right.bits)),
    ];
    pieces.extend(filled(match of {
        CommonOf::Divisor => {
            "), struct(ABS(CAST(# AS DECIMAL(20,0))) AS x, ABS(CAST(@ AS DECIMAL(20,0))) AS y), (s, i) -> IF(s.y = 0, s, struct(s.y AS x, CAST(s.x % s.y AS DECIMAL(20,0)) AS y)), s -> s.x + s.y)"
        }
        CommonOf::Multiple => {
            "), struct(ABS(CAST(# AS DECIMAL(20,0))) AS x, ABS(CAST(@ AS DECIMAL(20,0))) AS y, ABS(CAST(# AS DECIMAL(20,0))) AS a, ABS(CAST(@ AS DECIMAL(20,0))) AS b), (s, i) -> IF(s.y = 0, s, struct(s.y AS x, CAST(s.x % s.y AS DECIMAL(20,0)) AS y, s.a AS a, s.b AS b)), s -> IF(s.x = 0, 0, CAST(s.a / s.x AS DECIMAL(20,0)) * s.b) + s.y)"
        }
    }));
    cast(pieces, wanted)
}

/// The type of the answer. One without an equal here takes a decimal: of a side's size for a divisor, and one that holds every answer for a multiple. `None` past 38 digits.
fn wanted(
    of: CommonOf,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<NumberType> {
    if let Some(kind) = column_type(result) {
        return Some(kind);
    }
    let digits = |side| {
        column_type(side)?;
        digits_of_whole(side)
    };
    let (left, right) = (digits(left)?, digits(right)?);
    let precision = match of {
        CommonOf::Divisor => left.max(right),
        CommonOf::Multiple => left.checked_add(right)?,
    };
    (precision <= MAX_PRECISION).then_some(NumberType::Decimal(DecimalType {
        precision,
        scale: 0,
    }))
}

/// How many steps Euclid's method needs for numbers of this many bits, at most, and a few more.
fn steps(bits: u16) -> Piece {
    Piece::Number(u128::from(bits.saturating_mul(3) / 2).saturating_add(2))
}
