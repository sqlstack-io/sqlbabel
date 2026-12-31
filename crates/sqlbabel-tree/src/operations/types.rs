//! The shape of what a warehouse supplies for `Extreme`.

use crate::operations::models::NumberType;
use crate::writing::models::Piece;

/// The warehouse's type for a number. `None` when it has none that holds every value.
pub type StoredType = fn(NumberType) -> Option<NumberType>;

/// The SQL for one side of the first type in the second, which fails when that does not hold it. `None` when there is no such SQL.
pub type CastSide = fn(Vec<Piece>, NumberType, NumberType) -> Option<Vec<Piece>>;
