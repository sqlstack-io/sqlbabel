//! Digits of a number that the bits they are written in may not hold.

use sqlbabel_tree::operations::models::{DigitsBelowZero, Operation, WholeType};
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::models::Warehouse;

/// The bits BigQuery calculates in.
const BIGQUERY_BITS: u16 = 64;

/// `written`, with a wider number where a calculation can give one the bits do not hold. Snowflake and BigQuery calculate in more bits than most sources, so an answer that fails there would come back as the digits of another number. A recipe fails on such a number, or refuses.
pub(crate) fn in_shown_bits(
    written: Operation,
    operands: &[Node],
    warehouse: Warehouse,
) -> Operation {
    let Operation::WholeDigits {
        value,
        base,
        below_zero: DigitsBelowZero::Bits(bits),
        letters,
        whole_groups_of,
    } = written
    else {
        return written;
    };
    let calculates_wider = match warehouse {
        Warehouse::Snowflake => true,
        Warehouse::BigQuery => bits < BIGQUERY_BITS,
        _ => false,
    };
    if !value.signed || !calculates_wider || operands.iter().all(is_held) {
        return written;
    }
    Operation::WholeDigits {
        value: WholeType {
            bits: bits.saturating_mul(2),
            signed: true,
        },
        base,
        below_zero: DigitsBelowZero::Bits(bits),
        letters,
        whole_groups_of,
    }
}

/// Whether `node` is always a number its own type holds.
fn is_held(node: &Node) -> bool {
    match node {
        Node::Column(_) | Node::Value(_) => true,
        Node::Operation {
            operation:
                Operation::WholeReplace { .. }
                | Operation::Extreme { .. }
                | Operation::CountBits { .. }
                | Operation::Sign { .. },
            operands,
        } => operands.iter().all(is_held),
        Node::Operation { .. } => false,
    }
}
