//! The tree's nodes. None holds SQL: names and values are data, which the tree itself escapes.

use crate::operations::models::Operation;

/// One expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    /// A constant.
    Value(Value),
    /// A column.
    Column(Column),
    /// An operation on other nodes.
    Operation {
        /// What it does.
        operation: Operation,
        /// What it does it to, in the operation's own order.
        operands: Vec<Node>,
    },
}

/// A constant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// NULL.
    Null,
    /// True or false.
    Boolean(bool),
    /// A whole number.
    Integer(i64),
    /// Text, as the characters it holds.
    Text(String),
}

/// A column by its exact name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    /// The table or alias it is read from.
    pub relation: Option<String>,
    /// Its name.
    pub name: String,
}
