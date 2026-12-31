//! The two sides of a greatest or a least, as its function takes them.

use crate::operations::main::exact_extreme::exact_extreme;
use crate::operations::main::holds_whole::holds_whole;
use crate::operations::models::{ExtremeFunctions, NumberType};
use crate::writing::models::Piece;

/// Both sides in the type of `result`, which fails when that does not hold one. A side the warehouse puts in that type by itself is left alone. `None` when it has no such type.
pub(crate) fn exact_sides(
    [left, right]: [NumberType; 2],
    result: NumberType,
    functions: ExtremeFunctions,
) -> Option<[Vec<Piece>; 2]> {
    let (left, right) = ((functions.stored)(left)?, (functions.stored)(right)?);
    let every = NumberType::Decimal(exact_extreme(left, right)?);
    let wanted = match (functions.stored)(result) {
        Some(wanted) => wanted,
        None if matches!(result, NumberType::Whole(_)) => (functions.stored)(every)?,
        None => return None,
    };
    let both_decimal = matches!(
        (left, right),
        (NumberType::Decimal(_), NumberType::Decimal(_))
    );
    let by_itself = left == wanted || right == wanted || (both_decimal && every == wanted);
    let side = |position: usize, own: NumberType, alone: bool| {
        let operand = vec![Piece::Operand(position)];
        if alone {
            Some(operand)
        } else {
            (functions.cast)(operand, own, wanted)
        }
    };
    let second = fits(right, wanted);
    let first = fits(left, wanted) && (by_itself || !second);
    Some([side(0, left, first)?, side(1, right, second)?])
}

/// Whether `wanted` holds every value of `side`, and a warehouse converts one to the other without being told.
fn fits(side: NumberType, wanted: NumberType) -> bool {
    match (side, wanted) {
        (NumberType::Whole(side), NumberType::Whole(wanted)) => holds_whole(wanted, side),
        (NumberType::Decimal(side), NumberType::Decimal(wanted)) => {
            side.scale <= wanted.scale
                && side.precision.saturating_sub(side.scale)
                    <= wanted.precision.saturating_sub(wanted.scale)
        }
        _ => false,
    }
}
