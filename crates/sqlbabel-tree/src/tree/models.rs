//! The tree's nodes. None holds SQL: names and values are data, which the tree itself escapes.

use crate::operations::models::{DecimalType, FloatWidth, Operation, WholeType};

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
    /// A number written with a decimal point.
    Decimal(DecimalConstant),
    /// A 64-bit floating-point number that is not infinite or NaN.
    Double(DoubleConstant),
    /// Text, as the characters it holds.
    Text(String),
}

/// An exact decimal: `unscaled` with its point moved `scale` places to the left. `1.50` is 150 and 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecimalConstant {
    /// Every digit, as a whole number.
    pub unscaled: i128,
    /// How many of the digits come after the point.
    pub scale: u8,
}

/// A 64-bit floating-point number, by its bits, so two are equal only when every bit is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DoubleConstant {
    /// Its bits, as `f64::to_bits` gives them.
    pub bits: u64,
}

/// Which zeros an expression can give in floating point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ZeroSigns {
    /// 0.
    pub(crate) plus: bool,
    /// -0.
    pub(crate) minus: bool,
}

/// A column by its exact name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    /// The table or alias it is read from.
    pub relation: Option<String>,
    /// Its name.
    pub name: String,
}

/// A column a query can read. The caller gives a reader these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedColumn {
    /// The column, by the name the warehouse stores.
    pub column: Column,
    /// Its type.
    pub kind: ColumnType,
}

/// A column's type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnType {
    /// An exact decimal.
    Decimal(DecimalType),
    /// A whole number.
    Whole(WholeType),
    /// A floating-point number.
    Float(FloatWidth),
    /// A list of floating-point numbers of one width.
    FloatList(FloatWidth),
    /// A type no form reads yet.
    Other,
}

/// Why SQL was not read. Nothing is guessed: whatever a reader does not know, it does not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unread {
    /// SQL no form covers yet.
    Unsupported,
    /// A column the caller did not list.
    UnknownColumn(String),
    /// A name more than one listed column has.
    AmbiguousColumn(String),
    /// Operand types no form covers yet.
    UnsupportedTypes,
}
