//! A calculated whole number whose digits are asked for.

use sqlbabel_tree::operations::models::{NumberType, Operation, PastRounding, PastType, WholeType};
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::_helpers::differences::can_be_too_large;

/// The bits BigQuery calculates in.
const BIGQUERY_BITS: u16 = 64;

/// The operands of `operation`, with a step around each calculation that fails where the source's own would. Snowflake and BigQuery calculate in more bits than most sources, and digits of a number the source cannot have look like those of another one.
pub(crate) fn within_type(
    operation: Operation,
    operands: &[Node],
    warehouse: Warehouse,
) -> Vec<Node> {
    if matches!(operation, Operation::WholeDigits { .. }) {
        operands
            .iter()
            .map(|operand| held(operand, warehouse))
            .collect()
    } else {
        operands.to_vec()
    }
}

/// `node`, and every calculation inside it, failing past its own type.
fn held(node: &Node, warehouse: Warehouse) -> Node {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return node.clone();
    };
    let inside = Node::Operation {
        operation: *operation,
        operands: operands
            .iter()
            .map(|operand| held(operand, warehouse))
            .collect(),
    };
    match failing_type(*operation) {
        Some(kind) if can_be_too_large(*operation) && is_wider(warehouse, kind) => {
            Node::Operation {
                operation: Operation::WholeWithin(kind),
                operands: vec![inside],
            }
        }
        _ => inside,
    }
}

/// Whether `warehouse` calculates in more bits than `kind` has.
fn is_wider(warehouse: Warehouse, kind: WholeType) -> bool {
    match warehouse {
        Warehouse::Snowflake => true,
        Warehouse::BigQuery => kind.bits < BIGQUERY_BITS,
        _ => false,
    }
}

/// The whole-number type past which `operation` fails, if it has one.
fn failing_type(operation: Operation) -> Option<WholeType> {
    match operation {
        Operation::WholeArithmetic {
            result,
            past: PastType::Error,
            ..
        }
        | Operation::WholeNegate {
            result,
            past: PastType::Error,
            ..
        }
        | Operation::Common {
            result,
            past: PastType::Error,
            ..
        }
        | Operation::WholeRound {
            result,
            past: PastRounding::Error,
            ..
        }
        | Operation::WholeAbsolute { result, .. }
        | Operation::WholeDivide {
            result: NumberType::Whole(result),
            ..
        } => Some(result),
        _ => None,
    }
}
