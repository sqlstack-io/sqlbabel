//! How many bits of a whole number are 1.

use sqlbabel_tree::operations::models::{Operation, WholeType};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::models::Kind;

/// The most bits of a number whose count a TINYINT holds, if it is signed.
const MOST_OF_A_TINYINT: u16 = 64;
/// The type it does not take.
const UHUGEINT: WholeType = WholeType {
    bits: 128,
    signed: false,
};

/// `bit_count` counts the bits of the number's own type. It gives a TINYINT, or a SMALLINT where that does not hold the answer, and does not take a UHUGEINT.
pub(crate) fn count_bits((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let Kind::Whole(whole) = kind else {
        return Err(Unread::UnsupportedTypes);
    };
    if whole == UHUGEINT {
        return Err(Unread::UnsupportedTypes);
    }
    let is_small =
        whole.bits < MOST_OF_A_TINYINT || (whole.signed && whole.bits == MOST_OF_A_TINYINT);
    let result = WholeType {
        bits: if is_small { 8 } else { 16 },
        signed: true,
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
