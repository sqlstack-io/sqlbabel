//! One expression through its reader, then through every writer.

use std::collections::BTreeMap;

use sqlbabel_tree::operations::models::{NumberType, WholeType};
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::models::Warehouse;
use sqlbabel_write::writers::main::column_type::column_type;
use sqlbabel_write::writers::main::write::write;
use sqlbabel_write::writers::models::Differences;

use crate::forms::_helpers::reading::read;
use crate::forms::_helpers::shape::shape;
use crate::forms::_helpers::warehouses::WAREHOUSES;
use crate::forms::models::{Asked, Kind, Shown, ShownSql};

/// The tree `asked` is read as and what each warehouse's writer makes of it.
pub(crate) fn show(asked: &Asked) -> Shown {
    match read(asked) {
        Ok(node) => Shown {
            tree: Some(shape(&node)),
            unread: None,
            written: WAREHOUSES
                .iter()
                .map(|(name, warehouse)| (*name, written(asked, &node, *warehouse)))
                .collect(),
        },
        Err(reason) => Shown {
            tree: None,
            unread: Some(reason),
            written: BTreeMap::new(),
        },
    }
}

fn written(asked: &Asked, node: &Node, warehouse: Warehouse) -> ShownSql {
    let refused = |reason: String| ShownSql {
        sql: None,
        columns: Vec::new(),
        differences: Vec::new(),
        refused: Some(reason),
    };
    let Some(columns) = asked
        .columns
        .iter()
        .map(|column| stored(column.kind, warehouse))
        .collect::<Option<Vec<Kind>>>()
    else {
        return refused("no column type holds every value".to_owned());
    };
    match write(node, warehouse, Differences::Allowed) {
        Ok(written) => ShownSql {
            sql: Some(written.sql),
            columns,
            differences: written.differences.iter().map(|one| one.name).collect(),
            refused: None,
        },
        Err(refusal) => refused(refusal.to_string()),
    }
}

/// The most decimals a Snowflake number has. Every other warehouse here takes 38.
const SNOWFLAKE_DECIMALS: u8 = 37;

/// The type a column has on `warehouse`.
fn stored(kind: Kind, warehouse: Warehouse) -> Option<Kind> {
    // a warehouse without 32-bit numbers keeps them in 64 bits, which holds each of them exactly
    if matches!(kind, Kind::Float(32))
        && matches!(warehouse, Warehouse::Snowflake | Warehouse::BigQuery)
    {
        return Some(Kind::Float(64));
    }
    if warehouse == Warehouse::Snowflake
        && matches!(kind, Kind::Decimal(_, scale) if scale > SNOWFLAKE_DECIMALS)
    {
        return None;
    }
    let Kind::Whole(bits, signed) = kind else {
        return Some(kind);
    };
    match column_type(WholeType { bits, signed }, warehouse)? {
        NumberType::Whole(whole) => Some(Kind::Whole(whole.bits, whole.signed)),
        NumberType::Decimal(decimal) => Some(Kind::Decimal(decimal.precision, decimal.scale)),
    }
}
