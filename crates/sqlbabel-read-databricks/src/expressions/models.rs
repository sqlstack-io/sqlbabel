//! What Databricks takes an expression's type to be.

use sqlbabel_tree::operations::models::DecimalType;

/// An expression's type, as far as an operation needs to know it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// An exact decimal.
    Decimal(DecimalType),
    /// A whole number written in the query, with this many digits.
    WholeNumber(u8),
    /// A type no form reads yet.
    Other,
}
