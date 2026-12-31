//! `gcd_lcm`: Snowflake's SQL for the greatest common divisor and the lowest common multiple.

use sqlbabel_tree::operations::main::exact::digits_of_whole::digits_of_whole;
use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{CommonOf, DecimalType, NumberType, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::main::column_type::column_type;

/// The most digits a Snowflake number holds.
const MAX_PRECISION: u8 = 38;

/// Snowflake has neither, so `REDUCE` works out Euclid's method: the pair becomes the second number and the remainder until that is zero. A multiple divides one number by the answer before it multiplies, so no step is larger than the multiple. The numbers go in from outside the lambda: a column named like one of its own names would be taken for that.
pub(crate) fn gcd_lcm(
    of: CommonOf,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<Vec<Piece>> {
    column_type(left)?;
    column_type(right)?;
    let NumberType::Decimal(wanted) = wanted(of, left, right, result)? else {
        return None;
    };
    let mut pieces = match of {
        CommonOf::Divisor => Vec::new(),
        CommonOf::Multiple => filled("(DIV0(ABS(#), "),
    };
    pieces.extend([
        Piece::Sql("REDUCE(ARRAY_GENERATE_RANGE(0, "),
        steps(left.bits.max(right.bits)),
    ]);
    pieces.extend(filled("), [ABS(#), ABS(@)], (s, i) -> IFF(s[1]::NUMBER(38,0) = 0, s, [s[1], MOD(s[0]::NUMBER(38,0), s[1]::NUMBER(38,0))]))[0]::NUMBER("));
    if of == CommonOf::Multiple {
        pieces.extend(filled("38,0)) * ABS(@))::NUMBER("));
    }
    pieces.extend([Piece::Number(wanted.precision.into()), Piece::Sql(",0)")]);
    Some(pieces)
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
