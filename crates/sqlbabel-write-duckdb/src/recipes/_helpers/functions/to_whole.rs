//! `to_whole`: DuckDB's SQL for a number cast to a whole-number type.

use sqlbabel_tree::operations::models::{PastType, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;

/// DuckDB has every type of up to 128 bits. `CAST` fails past one, and `TRY_CAST` gives NULL.
pub(crate) fn to_whole(result: WholeType, past: PastType) -> Option<Vec<Piece>> {
    let mut pieces = match past {
        PastType::Error => Vec::new(),
        PastType::Null => vec![Piece::Sql("TRY_")],
        PastType::Wraps => return None,
    };
    pieces.extend(cast(vec![Piece::Operand(0)], result)?);
    Some(pieces)
}
