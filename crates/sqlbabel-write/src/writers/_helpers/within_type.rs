//! A calculated whole number whose digits, or 1 bits, are asked for, that a cast makes NULL when it is too large, that a cast does not look at both ends for, or that is divided by what can become NULL.

use sqlbabel_tree::operations::main::exact::passed_ends::passed_ends;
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
        || leaves_an_end(operation, operands, warehouse)
    {
        operands
            .iter()
            .map(|operand| match operation {
                Operation::ToWhole {
                    value: NumberType::Decimal(_),
                    result,
                    ..
                } if warehouse == Warehouse::BigQuery && holds_more(operand) => Node::Operation {
                    operation: Operation::WholeWithin(result),
                    operands: vec![held(operand, warehouse)],
                },
                _ => held(operand, warehouse),
            })
            .collect()
    } else {
        operands.to_vec()
    }
}

/// Whether `node` has a calculation that can be too large for the source's type. A BIGNUMERIC holds such a decimal when it has one digit more.
fn holds_more(node: &Node) -> bool {
    matches!(node, Node::Operation { operation, operands }
        if can_be_too_large(*operation) || operands.iter().any(holds_more))
}

/// Whether `operation` is a cast whose SQL does not look at both ends of its type, because no number of the source's type is past one, though a number too large for that type can be. One step from a signed column gives at most twice its bits.
fn leaves_an_end(operation: Operation, operands: &[Node], warehouse: Warehouse) -> bool {
    let Operation::ToWhole { value, result, .. } = operation else {
        return false;
    };
    let own = |kind: WholeType| kind.bits.saturating_sub(u16::from(kind.signed));
    let has_room = matches!(value, NumberType::Whole(kind)
        if kind.signed && own(result) > own(kind).saturating_mul(2));
    column_type(result, warehouse) != Some(NumberType::Whole(result))
        && passed_ends(value, result) != [true, true]
        && !(has_room && operands.iter().all(is_one_step))
}

/// Whether nothing is calculated inside `node` before its own step.
fn is_one_step(node: &Node) -> bool {
    let Node::Operation { operands, .. } = node else {
        return true;
    };
    operands
        .iter()
        .all(|inside| !matches!(inside, Node::Operation { .. }))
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
