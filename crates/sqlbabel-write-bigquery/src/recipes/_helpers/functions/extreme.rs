//! `extreme`: BigQuery's SQL for the greatest or the least of two values.

use sqlbabel_tree::operations::main::extreme_sql::extreme_sql;
use sqlbabel_tree::operations::models::{
    ExtremeFunctions, ExtremeOf, FloatWidth, NanBeside, Nulls, NumberType, Operation, Pick,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::_helpers::operators::exact_divide::fits_bignumeric;
use crate::recipes::main::column_type::column_type;

/// `GREATEST` and `LEAST` give NULL when either side is. `MAX` and `MIN` over an array of both skip it.
pub(crate) fn extreme(operation: Operation) -> Option<Vec<Piece>> {
    let Operation::Extreme { pick, nulls, value } = operation else {
        return None;
    };
    if let ExtremeOf::Float { width, nan } = value {
        return (width == FloatWidth::Double).then(|| float_extreme(pick, nulls, nan));
    }
    let (greatest, least, close) = match nulls {
        Nulls::NullIfAny => ("GREATEST(", "LEAST(", ")"),
        Nulls::Skipped => (
            "(SELECT MAX(v) FROM UNNEST([",
            "(SELECT MIN(v) FROM UNNEST([",
            "]) v)",
        ),
    };
    extreme_sql(
        operation,
        ExtremeFunctions {
            greatest,
            least,
            close,
            nulls,
            stored: |kind| match kind {
                NumberType::Whole(whole) => column_type(whole),
                NumberType::Decimal(decimal) => fits_bignumeric(decimal).then_some(kind),
            },
            cast: |side, _, wanted| cast(side, wanted),
        },
    )
}

/// NaN is the answer of every one of its functions. Skipping it takes the numbers that are not NaN first, and `MAX` gives the NaN when there is no other.
fn float_extreme(pick: Pick, nulls: Nulls, nan: NanBeside) -> Vec<Piece> {
    let (open, close) = match (pick, nulls, nan) {
        (Pick::Greatest, Nulls::NullIfAny, NanBeside::Wins) => ("GREATEST(", ")"),
        (Pick::Least, Nulls::NullIfAny, NanBeside::Wins) => ("LEAST(", ")"),
        (Pick::Greatest, Nulls::Skipped, NanBeside::Wins) => {
            ("(SELECT MAX(v) FROM UNNEST([", "]) v)")
        }
        (Pick::Least, Nulls::Skipped, NanBeside::Wins) => ("(SELECT MIN(v) FROM UNNEST([", "]) v)"),
        (Pick::Greatest, Nulls::Skipped, NanBeside::Skipped) => (
            "(SELECT COALESCE(MAX(IF(IS_NAN(v), NULL, v)), MAX(v)) FROM UNNEST([",
            "]) v)",
        ),
        (Pick::Least, Nulls::Skipped, NanBeside::Skipped) => (
            "(SELECT COALESCE(MIN(IF(IS_NAN(v), NULL, v)), MAX(v)) FROM UNNEST([",
            "]) v)",
        ),
        (Pick::Greatest, Nulls::NullIfAny, NanBeside::Skipped) => (
            "(SELECT IF(COUNTIF(v IS NULL) > 0, NULL, COALESCE(MAX(IF(IS_NAN(v), NULL, v)), MAX(v))) FROM UNNEST([",
            "]) v)",
        ),
        (Pick::Least, Nulls::NullIfAny, NanBeside::Skipped) => (
            "(SELECT IF(COUNTIF(v IS NULL) > 0, NULL, COALESCE(MIN(IF(IS_NAN(v), NULL, v)), MAX(v))) FROM UNNEST([",
            "]) v)",
        ),
    };
    vec![
        Piece::Sql(open),
        Piece::Operand(0),
        Piece::Sql(", "),
        Piece::Operand(1),
        Piece::Sql(close),
    ]
}
