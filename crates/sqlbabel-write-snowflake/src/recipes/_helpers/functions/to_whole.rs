//! `to_whole`: Snowflake's SQL for a number cast to a whole-number type.

use sqlbabel_tree::operations::main::exact::exact_decimal::exact_decimal;
use sqlbabel_tree::operations::main::exact::passed_ends::passed_ends;
use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::whole_within::whole_within;
use sqlbabel_tree::operations::models::{NumberType, PastType, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::as_number;
use crate::recipes::main::column_type::column_type;

/// The most digits a decimal holds.
const MAX_PRECISION: u8 = 38;

/// Snowflake holds every whole number as a number without decimals, so the ends of the type are tested. A type it has no equal of becomes a number that holds every value cast.
pub(crate) fn to_whole(value: NumberType, result: WholeType, past: PastType) -> Option<Vec<Piece>> {
    let wanted = match column_type(result) {
        Some(NumberType::Decimal(kind)) => kind,
        Some(NumberType::Whole(_)) => return None,
        None => {
            let every = exact_decimal(value)?;
            if every.precision > MAX_PRECISION {
                return None;
            }
            every
        }
    };
    let own = match value {
        NumberType::Whole(kind) => column_type(kind)?,
        NumberType::Decimal(_) => value,
    };
    let failure = match past {
        PastType::Error => filled("CAST('number out of range' AS NUMBER(38, 0))"),
        PastType::Null => vec![Piece::Sql("NULL")],
        PastType::Wraps => return None,
    };
    let answer = whole_within(result, passed_ends(value, result), failure)?;
    if own == NumberType::Decimal(wanted) {
        return Some(answer);
    }
    Some(as_number(answer, wanted))
}
