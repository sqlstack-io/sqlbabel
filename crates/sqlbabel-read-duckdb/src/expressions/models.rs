//! What DuckDB takes an expression's type to be.

use sqlbabel_tree::operations::models::{DecimalType, FloatWidth, WholeType};

/// An expression's type, as far as an operation needs to know it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// An exact decimal.
    Decimal(DecimalType),
    /// A whole number.
    Whole(WholeType),
    /// This whole number, written in the query. Its type depends on what is beside it.
    WholeNumber(i64),
    /// A floating-point number.
    Float(FloatWidth),
    /// A list of 64-bit floating-point numbers.
    DoubleList,
    /// A type no form reads yet.
    Other,
}
