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
    /// The columns, each an exact decimal.
    pub columns: Vec<AskedColumn>,
}

/// A decimal column.
#[derive(Debug, Deserialize)]
pub struct AskedColumn {
    /// Its name, as the warehouse stores it.
    pub name: String,
    /// Its digits in all, then after the point.
    pub decimal: (u8, u8),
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
    /// The known differences in it, by name.
    pub differences: Vec<&'static str>,
    /// Why the writer refused.
    pub refused: Option<String>,
}
