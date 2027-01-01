//! The shape of the functions a warehouse supplies.

use crate::operations::models::Operation;
use crate::writing::models::Piece;

/// Changes the finished recipe for an operation so that both operands are always worked out. `None` when it cannot.
pub type BothSides = fn(Operation, Vec<Piece>) -> Option<Vec<Piece>>;

/// Changes the finished recipe for an operation with one or two operands, the number given, so that each is worked out once and then used by name.
pub type Hold = fn(usize, Vec<Piece>) -> Vec<Piece>;
