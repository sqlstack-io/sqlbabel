//! `holds_whole`: whether one whole-number type holds every value of another.

use crate::operations::models::WholeType;

/// Whether every value of `other` is a value of `kind`.
pub fn holds_whole(kind: WholeType, other: WholeType) -> bool {
    if kind.signed == other.signed {
        kind.bits >= other.bits
    } else {
        kind.signed && kind.bits > other.bits
    }
}
