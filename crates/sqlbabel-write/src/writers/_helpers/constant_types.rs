//! `constant_types`: a whole number written in the query has the warehouse's own type, not the source's.

use sqlbabel_tree::operations::models::{ExtremeOf, NumberType, Operation, WholeType};
use sqlbabel_tree::tree::models::{DecimalConstant, Node, Value};
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::_helpers::own_conversion::{MOST_DECIMALS_BESIDE, storage};

/// `operation` with the type `warehouse` gives each constant in `operands`. Only calculations on whole numbers depend on it.
pub(crate) fn on_constant_types(
    operation: Operation,
    operands: &[Node],
    warehouse: Warehouse,
) -> Operation {
    let kind = |position: usize, declared: WholeType, other: WholeType| match operands.get(position)
    {
        Some(Node::Value(Value::Integer(number))) => constant_type(*number, other, warehouse),
        _ => declared,
    };
    let mut typed = operation;
    if let Operation::WholeDivide {
        dividend: NumberType::Whole(left),
        divisor: NumberType::Whole(right),
        ..
    }
    | Operation::Remainder {
        dividend: NumberType::Whole(left),
        divisor: NumberType::Whole(right),
        ..
    } = &mut typed
    {
        (*left, *right) = (kind(0, *left, *right), kind(1, *right, *left));
        return typed;
    }
    let Operation::WholeArithmetic {
        operator,
        left,
        right,
        result,
        past,
    } = operation
    else {
        return operation;
    };
    Operation::WholeArithmetic {
        operator,
        left: kind(0, left, right),
        right: kind(1, right, left),
        result,
        past,
    }
}

/// `operands` of a decimal operation, with a whole number written as a decimal where `warehouse` would not make it one. With no decimal beside it, it would be worked out in whole numbers, which hold fewer digits. ClickHouse also squeezes it into the storage of the decimal beside it, and in a remainder DuckDB counts it as 10 digits, which can make the answer floating point. In a greatest or least Databricks and DuckDB count it as 10 or more too, which matters to an operation around it (`inside`) and beside many decimals.
pub(crate) fn as_decimals(
    operation: Operation,
    operands: Vec<Node>,
    warehouse: Warehouse,
    inside: bool,
) -> Vec<Node> {
    let squeezed = match operation {
        Operation::Arithmetic { left, right, .. } => {
            warehouse == Warehouse::ClickHouse
                && operands.iter().zip([(left, right), (right, left)]).any(
                    |(operand, (own, other))| {
                        is_whole(operand) && storage(own.precision) > storage(other.precision)
                    },
                )
        }
        Operation::Negate { .. } | Operation::Absolute { .. } => false,
        Operation::Extreme {
            value:
                ExtremeOf::Exact {
                    result: NumberType::Decimal(result),
                    ..
                },
            ..
        } => {
            let counts_ten = matches!(warehouse, Warehouse::Databricks | Warehouse::DuckDb);
            counts_ten && (inside || result.scale > MOST_DECIMALS_BESIDE)
        }
        Operation::WholeDivide {
            dividend, divisor, ..
        }
        | Operation::Remainder {
            dividend, divisor, ..
        } => [dividend, divisor]
            .iter()
            .any(|side| matches!(side, NumberType::Decimal(_))),
        _ => return operands,
    };
    if !squeezed && !operands.iter().all(is_whole) {
        return operands;
    }
    operands.into_iter().map(as_decimal).collect()
}

fn is_whole(operand: &Node) -> bool {
    matches!(operand, Node::Value(Value::Integer(_)))
}

fn as_decimal(operand: Node) -> Node {
    match operand {
        Node::Value(Value::Integer(number)) => Node::Value(Value::Decimal(DecimalConstant {
            unscaled: number.into(),
            scale: 0,
        })),
        other => other,
    }
}

/// The type of `number` beside a value of type `other`. DuckDB picks it before the minus sign, so `-2147483648` is a BIGINT there.
fn constant_type(number: i64, other: WholeType, warehouse: Warehouse) -> WholeType {
    let signed = |bits: u16| WholeType { bits, signed: true };
    let by_size = if (i64::from(i32::MIN)..=i64::from(i32::MAX)).contains(&number) {
        signed(32)
    } else {
        signed(64)
    };
    match warehouse {
        Warehouse::DuckDb if holds(other, number) => other,
        Warehouse::DuckDb if number == i64::from(i32::MIN) => signed(64),
        Warehouse::ClickHouse => [8, 16, 32, 64]
            .into_iter()
            .map(|bits| WholeType {
                bits,
                signed: number < 0,
            })
            .find(|kind| holds(*kind, number))
            .unwrap_or(signed(64)),
        Warehouse::BigQuery => signed(64),
        Warehouse::DuckDb | Warehouse::Databricks | Warehouse::Postgres | Warehouse::Snowflake => {
            by_size
        }
    }
}

/// Whether `kind` holds `number`.
fn holds(kind: WholeType, number: i64) -> bool {
    let needed = 64
        - if number < 0 {
            number.leading_ones()
        } else {
            number.leading_zeros()
        };
    if number < 0 && !kind.signed {
        return false;
    }
    needed + u32::from(kind.signed) <= u32::from(kind.bits)
}
