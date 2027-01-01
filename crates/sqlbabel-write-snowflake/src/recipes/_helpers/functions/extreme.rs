//! `extreme`: Snowflake's SQL for the greatest or the least of two values.

use sqlbabel_tree::operations::main::sql::extreme_sql::extreme_sql;
use sqlbabel_tree::operations::models::{ExtremeFunctions, Nulls, NumberType, Operation};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::operators::whole_divide::{cast, stored};

/// `GREATEST` and `LEAST` give NULL when either side is, and have a second version that skips it.
pub(crate) fn extreme(operation: Operation) -> Option<Vec<Piece>> {
    let Operation::Extreme { nulls, .. } = operation else {
        return None;
    };
    let (greatest, least) = match nulls {
        Nulls::Skipped => ("GREATEST_IGNORE_NULLS(", "LEAST_IGNORE_NULLS("),
        _ => ("GREATEST(", "LEAST("),
    };
    extreme_sql(
        operation,
        ExtremeFunctions {
            greatest,
            least,
            close: ")",
            nulls,
            stored: |kind| stored(kind).map(NumberType::Decimal),
            by_itself: |_, _, _| true,
            cast: |side, _, wanted| cast(side, stored(wanted)?),
        },
    )
}
