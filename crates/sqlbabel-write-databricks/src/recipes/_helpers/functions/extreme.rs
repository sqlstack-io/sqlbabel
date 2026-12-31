//! `extreme`: Databricks's SQL for the greatest or the least of two values.

use sqlbabel_tree::operations::main::sql::extreme_sql::extreme_sql;
use sqlbabel_tree::operations::models::{ExtremeFunctions, Nulls, NumberType, Operation};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::main::column_type::column_type;

/// The most digits a Databricks decimal holds.
const MAX_PRECISION: u8 = 38;

/// `GREATEST` and `LEAST` skip NULL. Their own common type can round instead of failing, so a side it does not hold is always cast.
pub(crate) fn extreme(operation: Operation) -> Option<Vec<Piece>> {
    extreme_sql(
        operation,
        ExtremeFunctions {
            greatest: "GREATEST(",
            least: "LEAST(",
            close: ")",
            nulls: Nulls::Skipped,
            stored,
            by_itself: |_, _, _| true,
            cast: |side, _, wanted| cast(side, wanted),
        },
    )
}

fn stored(kind: NumberType) -> Option<NumberType> {
    match kind {
        NumberType::Whole(whole) => column_type(whole),
        NumberType::Decimal(decimal) => (decimal.precision <= MAX_PRECISION).then_some(kind),
    }
}
