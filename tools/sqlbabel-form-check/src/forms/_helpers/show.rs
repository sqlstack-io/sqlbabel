//! One expression through its reader, then through every writer.

use std::collections::BTreeMap;

use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::models::Warehouse;
use sqlbabel_write::writers::main::write::write;
use sqlbabel_write::writers::models::Differences;

use crate::forms::_helpers::reading::read;
use crate::forms::_helpers::shape::shape;
use crate::forms::_helpers::warehouses::WAREHOUSES;
use crate::forms::models::{Asked, Shown, ShownSql};

/// The tree `asked` is read as and what each warehouse's writer makes of it.
pub(crate) fn show(asked: &Asked) -> Shown {
    match read(asked) {
        Ok(node) => Shown {
            tree: Some(shape(&node)),
            unread: None,
            written: WAREHOUSES
                .iter()
                .map(|(name, warehouse)| (*name, written(&node, *warehouse)))
                .collect(),
        },
        Err(reason) => Shown {
            tree: None,
            unread: Some(reason),
            written: BTreeMap::new(),
        },
    }
}

fn written(node: &Node, warehouse: Warehouse) -> ShownSql {
    match write(node, warehouse, Differences::Allowed) {
        Ok(written) => ShownSql {
            sql: Some(written.sql),
            differences: written.differences.iter().map(|one| one.name).collect(),
            refused: None,
        },
        Err(refusal) => ShownSql {
            sql: None,
            differences: Vec::new(),
            refused: Some(refusal.to_string()),
        },
    }
}
