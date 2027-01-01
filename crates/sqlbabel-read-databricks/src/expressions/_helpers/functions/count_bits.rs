//! How many bits of a whole number are 1.

use sqlbabel_tree::operations::models::{Operation, WholeType};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::models::Kind;

/// The bits it counts, whatever the type.
const COUNTED: u16 = 64;
/// The type of its answer.
const ANSWER: WholeType = WholeType {
    bits: 32,
    signed: true,
};

/// `bit_count` makes every number a 64-bit one first, so -1 has 64 whatever its type.
pub(crate) fn count_bits((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let Kind::Whole(whole) = kind else {
        return Err(Unread::UnsupportedTypes);
    };
    let operation = Operation::CountBits {
        value: whole,
        counted: COUNTED,
        result: ANSWER,
    };
    let node = Node::Operation {
        operation,
        operands: vec![value],
    };
    Ok((node, Kind::Whole(ANSWER)))
}
