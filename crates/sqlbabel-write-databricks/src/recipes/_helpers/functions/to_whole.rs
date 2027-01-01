//! `to_whole`: Databricks's SQL for a number cast to a whole-number type.

use sqlbabel_tree::operations::main::exact::exact_decimal::exact_decimal;
use sqlbabel_tree::operations::main::exact::passed_ends::passed_ends;
use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::whole_within::whole_within;
use sqlbabel_tree::operations::models::{NumberType, PastType, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::main::column_type::column_type;

/// The most digits a decimal holds.
const MAX_PRECISION: u8 = 38;

/// Databricks's own cast fails, or `TRY_CAST` gives NULL, past the types it has. Another type is a larger one there, so its ends are tested. A type without an equal there becomes a decimal that holds every value cast.
pub(crate) fn to_whole(value: NumberType, result: WholeType, past: PastType) -> Option<Vec<Piece>> {
    let wanted = match column_type(result) {
        Some(kind) => kind,
        None => {
            let every = exact_decimal(value)?;
            if every.precision > MAX_PRECISION {
                return None;
            }
            NumberType::Decimal(every)
        }
    };
    let own = match value {
        NumberType::Whole(kind) => column_type(kind)?,
        NumberType::Decimal(_) => value,
    };
    if wanted == NumberType::Whole(result) {
        let plain = cast(vec![Piece::Operand(0)], wanted)?;
        return match past {
            PastType::Error => Some(plain),
            PastType::Null => Some(
                [Piece::Sql("TRY_")]
                    .into_iter()
                    .chain(plain)
                    .collect::<Vec<_>>(),
            ),
            PastType::Wraps => None,
        };
    }
    let failure = match past {
        PastType::Error => filled("RAISE_ERROR('number out of range')"),
        PastType::Null => vec![Piece::Sql("NULL")],
        PastType::Wraps => return None,
    };
    let answer = whole_within(result, passed_ends(value, result), failure)?;
    if own == wanted {
        return Some(answer);
    }
    cast(answer, wanted)
}
