//! `digits_of_whole`: how many digits a whole-number type can need.

use crate::operations::models::WholeType;

/// The digits of the value of `kind` furthest from zero. `None` for a size no warehouse has.
pub fn digits_of_whole(kind: WholeType) -> Option<u8> {
    Some(match (kind.bits, kind.signed) {
        (8, _) => 3,
        (16, _) => 5,
        (32, _) => 10,
        (64, true) => 19,
        (64, false) => 20,
        (128, _) => 39,
        (256, true) => 77,
        (256, false) => 78,
        _ => return None,
    })
}
