//! A calculated whole number whose digits, or 1 bits, are asked for, that a cast makes NULL when it is too large, or that is divided by what can become NULL.

use sqlbabel_tree::operations::models::{NumberType, Operation, PastRounding, PastType, WholeType};
use sqlbabel_tree::tree::main::nulls_divisor::nulls_divisor;
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::_helpers::differences::can_be_too_large;
use crate::writers::main::column_type::column_type;

/// The operands of `operation`, with a step around each calculation that fails where the source's own would, or would wrap round. Not every warehouse has a type as small as the source's, and the digits or bits of a number the source cannot have look like those of another one. A NULL divisor, or a cast that gives NULL, would hide it.
pub(crate) fn within_type(
    operation: Operation,
    operands: &[Node],
    warehouse: Warehouse,
) -> Vec<Node> {
    if matches!(
        operation,
        Operation::WholeDigits { .. }
            | Operation::CountBits { .. }
            | Operation::ToWhole {
                past: PastType::Null,
                ..
            }
    ) || nulls_divisor(operation)
    {
        operands
            .iter()
            .map(|operand| held(operand, warehouse))
            .collect()
    } else {
        operands.to_vec()
    }
}

/// `node`, and every calculation inside it, failing past its own type. One that already does is left as it is: digits of a count of 1 bits come here twice.
fn held(node: &Node, warehouse: Warehouse) -> Node {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return node.clone();
    };
    if matches!(operation, Operation::WholeWithin(_)) {
        return node.clone();
    }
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

/// Whether `warehouse` calculates in more bits than `kind` has. ClickHouse does, but its SQL already fails past the type.
fn is_wider(warehouse: Warehouse, kind: WholeType) -> bool {
    warehouse != Warehouse::ClickHouse
        && column_type(kind, warehouse).is_some_and(|held| held != NumberType::Whole(kind))
}

/// The whole-number type past which `operation` fails or wraps round, if it has one.
fn failing_type(operation: Operation) -> Option<WholeType> {
    match operation {
        Operation::WholeArithmetic {
            result,
            past: PastType::Error | PastType::Wraps,
            ..
        }
        | Operation::WholeNegate {
            result,
            past: PastType::Error | PastType::Wraps,
            ..
        }
        | Operation::Common {
            result,
            past: PastType::Error | PastType::Wraps,
            ..
        }
        | Operation::WholeRound {
            result,
            past: PastRounding::Error | PastRounding::Wraps | PastRounding::MultipleBelow,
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
