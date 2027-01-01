//! `to_whole`: BigQuery's SQL for a number cast to a whole-number type.

use sqlbabel_tree::operations::main::exact::passed_ends::passed_ends;
use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::whole_within::whole_within;
use sqlbabel_tree::operations::models::{NumberType, PastType, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::whole_function::with_long_numbers;
use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::main::column_type::column_type;

/// BigQuery's own cast to INT64 fails, and `SAFE_CAST` gives NULL, past it. Another type is a larger one there, so its ends are tested.
pub(crate) fn to_whole(value: NumberType, result: WholeType, past: PastType) -> Option<Vec<Piece>> {
    let wanted = column_type(result)?;
    let own = match value {
        NumberType::Whole(kind) => column_type(kind)?,
        NumberType::Decimal(_) => value,
    };
    if wanted == NumberType::Whole(result) {
        let plain = cast(vec![Piece::Operand(0)], wanted)?;
        return match past {
            PastType::Error => Some(plain),
            PastType::Null => Some(
                [Piece::Sql("SAFE_")]
                    .into_iter()
                    .chain(plain)
                    .collect::<Vec<_>>(),
            ),
            PastType::Wraps => None,
        };
    }
    let failure = match past {
        PastType::Error => filled("ERROR('number out of range')"),
        PastType::Null => vec![Piece::Sql("NULL")],
        PastType::Wraps => return None,
    };
    let answer =
        whole_within(result, passed_ends(value, result), failure).map(with_long_numbers)?;
    if own == wanted {
        return Some(answer);
    }
    cast(answer, wanted)
}
