//! `to_whole`: PostgreSQL's SQL for a number cast to a whole-number type.

use sqlbabel_tree::operations::main::exact::passed_ends::passed_ends;
use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::whole_within::whole_within;
use sqlbabel_tree::operations::models::{NumberType, PastType, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::whole_function::PAST_ANY_TYPE;
use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::main::column_type::column_type;

/// PostgreSQL's own cast fails past the types it has. Another type is a larger one there, and no cast gives NULL, so the ends are tested.
pub(crate) fn to_whole(value: NumberType, result: WholeType, past: PastType) -> Option<Vec<Piece>> {
    let wanted = column_type(result)?;
    let own = match value {
        NumberType::Whole(kind) => column_type(kind)?,
        NumberType::Decimal(_) => value,
    };
    if wanted == NumberType::Whole(result) && past == PastType::Error {
        return cast(vec![Piece::Operand(0)], wanted);
    }
    let failure = match past {
        PastType::Error => cast(filled(PAST_ANY_TYPE), wanted)?,
        PastType::Null => vec![Piece::Sql("NULL")],
        PastType::Wraps => return None,
    };
    let answer = whole_within(result, passed_ends(value, result), failure)?;
    if own == wanted {
        return Some(answer);
    }
    cast(answer, wanted)
}
