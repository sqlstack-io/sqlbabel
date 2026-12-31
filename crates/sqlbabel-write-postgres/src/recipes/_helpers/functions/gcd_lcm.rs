//! `gcd_lcm`: PostgreSQL's SQL for the greatest common divisor and the lowest common multiple.

use sqlbabel_tree::operations::main::exact::holds_whole::holds_whole;
use sqlbabel_tree::operations::models::{CommonOf, DecimalType, NumberType, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::main::column_type::column_type;

/// The smallest type they take when both sides have it.
const INTEGER: WholeType = WholeType {
    bits: 32,
    signed: true,
};
/// A decimal that holds every BIGINT.
const LONG: NumberType = NumberType::Decimal(DecimalType {
    precision: 20,
    scale: 0,
});

/// They answer in the wider side's type and fail past it. The left side is widened first when the answer has a wider type, or when both are SMALLINT, which they do not take. Beside a decimal they answer in one of any size.
pub(crate) fn gcd_lcm(
    of: CommonOf,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let wanted = column_type(result)?;
    let name = match of {
        CommonOf::Divisor => "gcd(",
        CommonOf::Multiple => "lcm(",
    };
    let called = |first: Vec<Piece>| {
        let mut pieces = vec![Piece::Sql(name)];
        pieces.extend(first);
        pieces.extend([Piece::Sql(", "), Piece::Operand(1), Piece::Sql(")")]);
        pieces
    };
    let plain = vec![Piece::Operand(0)];
    let (left_type, right_type) = (column_type(left)?, column_type(right)?);
    let (NumberType::Whole(first), NumberType::Whole(second), NumberType::Whole(last)) =
        (left_type, right_type, wanted)
    else {
        let has_decimal = [left_type, right_type]
            .iter()
            .any(|kind| matches!(kind, NumberType::Decimal(_)));
        let first = if has_decimal {
            plain
        } else {
            cast(plain, LONG)?
        };
        return cast(called(first), wanted);
    };
    let own = if holds_whole(first, second) {
        first
    } else {
        second
    };
    let wide = [own, last, INTEGER]
        .into_iter()
        .max_by_key(|kind| kind.bits)?;
    let answer = if wide == own {
        called(plain)
    } else {
        called(cast(plain, NumberType::Whole(wide))?)
    };
    if wide == last {
        return Some(answer);
    }
    cast(answer, wanted)
}
