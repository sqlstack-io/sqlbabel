//! A calculated whole number whose digits, or 1 bits, are asked for, that a cast makes NULL when it is too large, that a cast does not look at both ends for, or that is divided by what can become NULL.

use sqlbabel_tree::operations::main::exact::passed_ends::passed_ends;
use sqlbabel_tree::operations::models::{
    DecimalType, NumberType, Operation, PastRounding, PastType, Steps, WholeType,
};
use sqlbabel_tree::tree::main::nulls_divisor::nulls_divisor;
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::_helpers::differences::can_be_too_large;
use crate::writers::constants::MAX_PRECISION;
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
            .map(|operand| held(operand, warehouse))
            .collect()
    } else {
        operands.to_vec()
    }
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
    if matches!(
        operation,
        Operation::WholeWithin(_) | Operation::DecimalWithin(_)
    ) {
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
        _ => match failing_decimal(*operation) {
            Some(kind)
                if can_be_too_large(*operation) && holds_more(*operation, kind, warehouse) =>
            {
                Node::Operation {
                    operation: Operation::DecimalWithin(kind),
                    operands: vec![inside],
                }
            }
            _ => inside,
        },
    }
}

/// Whether `warehouse` gives some numbers past `kind` without an error: a BIGNUMERIC has one digit more, and the 128 bits that Snowflake and ClickHouse keep 38 digits in hold up to 1.7e38. A type of more digits is BIGNUMERIC's own, which holds up to 5.7e38 and fails past that by itself. ClickHouse's own steps are left as they are.
fn holds_more(operation: Operation, kind: DecimalType, warehouse: Warehouse) -> bool {
    match warehouse {
        Warehouse::BigQuery => kind.precision <= MAX_PRECISION,
        Warehouse::Snowflake => kind.precision == MAX_PRECISION,
        Warehouse::ClickHouse => {
            kind.precision == MAX_PRECISION
                && !matches!(
                    operation,
                    Operation::Arithmetic {
                        steps: Steps::Signed128,
                        ..
                    }
                )
        }
        _ => false,
    }
}

/// Whether working out `node` can pass the decimal type of a step in it that fails there.
pub(crate) fn can_pass_decimal(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    (failing_decimal(*operation).is_some() && can_be_too_large(*operation))
        || operands.iter().any(can_pass_decimal)
}

/// The decimal type past which `operation` fails or wraps round, if it has one.
fn failing_decimal(operation: Operation) -> Option<DecimalType> {
    match operation {
        Operation::Arithmetic {
            result,
            steps: Steps::Exact | Steps::Signed128,
            ..
        }
        | Operation::Round {
            result,
            past: PastRounding::Error,
            ..
        } => Some(result),
        _ => None,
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
