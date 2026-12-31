//! How many bits of a whole number are 1.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::types::models::DataType;
use sqlbabel_tree::operations::models::{Operation, WholeType};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::models::Kind;

/// The numbers of bits that are read.
const READ: [u16; 4] = [8, 16, 32, 64];
/// The only types that can be turned into bits.
const FEWEST_BITS: u16 = 32;
/// The type of its answer.
const ANSWER: WholeType = WholeType {
    bits: 64,
    signed: true,
};

/// The number in `a::bit(n)`, and `n`. `None` for anything else.
pub(crate) fn as_bits(argument: &Expression) -> Option<(&Expression, u16)> {
    let Expression::Cast(cast) = argument else {
        return None;
    };
    let DataType::Bit {
        length: Some(length),
    } = cast.to
    else {
        return None;
    };
    if cast.format.is_some() || cast.default.is_some() {
        return None;
    }
    READ.into_iter()
        .find(|bits| u32::from(*bits) == length)
        .map(|bits| (&cast.this, bits))
}

/// `bit_count(a::bit(n))` counts the lowest `n` bits of an INTEGER or a BIGINT. One with fewer is widened, and keeps its sign.
pub(crate) fn count_bits(
    (value, kind): (Node, Kind),
    counted: u16,
) -> Result<(Node, Kind), Unread> {
    let whole = match kind {
        Kind::Whole(whole) if whole.bits >= FEWEST_BITS => whole,
        _ => return Err(Unread::UnsupportedTypes),
    };
    let operation = Operation::CountBits {
        value: whole,
        counted,
        result: ANSWER,
    };
    let node = Node::Operation {
        operation,
        operands: vec![value],
    };
    Ok((node, Kind::Whole(ANSWER)))
}
