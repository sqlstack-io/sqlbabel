//! What is asked, and what is shown.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One expression of one warehouse, and the columns it can read.
#[derive(Debug, Deserialize)]
pub struct Asked {
    /// The warehouse whose SQL it is.
    pub warehouse: String,
    /// The expression.
    pub sql: String,
    /// The columns.
    pub columns: Vec<AskedColumn>,
}

/// A column.
#[derive(Debug, Deserialize)]
pub struct AskedColumn {
    /// Its name, as the warehouse stores it.
    pub name: String,
    /// Its type.
    #[serde(flatten)]
    pub kind: Kind,
}

/// A column's type.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// An exact decimal: its digits in all, then after the point.
    Decimal(u8, u8),
    /// A whole number: its bits, and whether it holds numbers below zero.
    Whole(u16, bool),
    /// A floating-point number: its bits.
    Float(u16),
    /// A list of floating-point numbers: the bits of each.
    Floats(u16),
}

/// The reader's tree and each writer's SQL, or why there is none.
#[derive(Debug, Serialize)]
pub struct Shown {
    /// The tree, or `null` when the reader refused.
    pub tree: Option<Value>,
    /// Why the reader refused.
    pub unread: Option<String>,
    /// What each writer makes of the tree. Empty when the reader refused.
    pub written: BTreeMap<&'static str, ShownSql>,
}

/// One writer's SQL.
#[derive(Debug, Serialize)]
pub struct ShownSql {
    /// The SQL, or `null` when the writer refused.
    pub sql: Option<String>,
    /// The type each column must have there, in order.
    pub columns: Vec<Kind>,
    /// The known differences in it, by name.
    pub differences: Vec<&'static str>,
    /// Why the writer refused.
    pub refused: Option<String>,
}
