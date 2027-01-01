//! What ClickHouse takes an expression's type to be.

use sqlbabel_tree::operations::models::{DecimalType, FloatWidth, WholeType};

/// An expression's type, as far as an operation needs to know it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// An exact decimal.
    Decimal(DecimalType),
    /// A whole number.
    Whole(WholeType),
    /// A whole number written in the query, with this many digits, and its own type.
    WholeNumber(u8, WholeType),
    /// A floating-point number.
    Float(FloatWidth),
    /// A list of 64-bit floating-point numbers.
    DoubleList,
    /// A type no form reads yet.
    Other,
}
