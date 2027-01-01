//! How many bits of a whole number are 1.

use sqlbabel_tree::operations::models::{Operation, WholeType};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::models::Kind;

/// The most bits a UInt8 can count.
const MOST_OF_A_BYTE: u16 = 128;

/// `bitCount` counts the bits of the number's own type. It gives a UInt8, or a UInt16 for a 256-bit number.
pub(crate) fn count_bits((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let Kind::Whole(whole) = kind else {
        return Err(Unread::UnsupportedTypes);
    };
    let result = WholeType {
        bits: if whole.bits > MOST_OF_A_BYTE { 16 } else { 8 },
        signed: false,
    };
    let operation = Operation::CountBits {
        value: whole,
        counted: whole.bits,
        result,
    };
    let node = Node::Operation {
        operation,
        operands: vec![value],
    };
    Ok((node, Kind::Whole(result)))
}
