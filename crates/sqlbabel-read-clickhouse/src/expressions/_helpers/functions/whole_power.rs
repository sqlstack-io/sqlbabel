//! `intExp2` and `intExp10`, which give a whole number.

use sqlbabel_tree::operations::models::{Operation, WholeType};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::models::Kind;

/// The type of every answer.
const ANSWER: WholeType = WholeType {
    bits: 64,
    signed: false,
};

/// `base` to the power of a whole-number column of at most 64 bits, the most ClickHouse takes. Nothing around it is read, because the next step would work on the largest UInt64 where the power did not fit.
pub(crate) fn whole_power(base: u8, (value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let Kind::Whole(whole) = kind else {
        return Err(Unread::UnsupportedTypes);
    };
    if whole.bits > ANSWER.bits {
        return Err(Unread::UnsupportedTypes);
    }
    if !matches!(value, Node::Column(_)) {
        return Err(Unread::Unsupported);
    }
    let node = Node::Operation {
        operation: Operation::WholePower {
            base,
            value: whole,
            result: ANSWER,
        },
        operands: vec![value],
    };
    Ok((node, Kind::Other))
}
