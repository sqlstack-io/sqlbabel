//! `arithmetic`: BigQuery's SQL for an add, a subtract or a multiply of two decimals.

use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::main::sql::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{DecimalType, Operator};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::operators::exact_divide::{fits_bignumeric, fits_numeric};

/// What a NUMERIC answers in.
pub(crate) const NUMERIC: DecimalType = DecimalType {
    precision: 38,
    scale: 9,
};
/// What a BIGNUMERIC answers in.
pub(crate) const BIGNUMERIC: DecimalType = DecimalType {
    precision: 76,
    scale: 38,
};

/// BigQuery's own operator when its answer has the wanted type. Otherwise the answer is worked out with every decimal, in BIGNUMERIC when a NUMERIC does not hold them, and rounded once. `None` when it has more than 38 decimals, or its type more than 38 digits before the point.
pub(crate) fn arithmetic(
    operator: Operator,
    left: DecimalType,
    right: DecimalType,
    result: DecimalType,
) -> Option<Vec<Piece>> {
    let big = !fits_numeric(left) || !fits_numeric(right);
    let plain = vec![
        Piece::Operand(0),
        Piece::Sql(operator_sql(operator)),
        Piece::Operand(1),
    ];
    if result == own_type(left, right) {
        return Some(plain);
    }
    let exact = exact_result(operator, left, right)?;
    if exact.scale > BIGNUMERIC.scale || !fits_bignumeric(result) {
        return None;
    }
    let widened = !big && !fits_numeric(exact);
    let mut pieces: Vec<Piece> = Vec::new();
    let rounds = result.scale < exact.scale;
    let narrows = (big || widened) && fits_numeric(result);
    let widens = !big && !widened && !fits_numeric(result);
    if narrows || widens {
        pieces.push(Piece::Sql("CAST("));
    }
    if rounds {
        pieces.push(Piece::Sql("ROUND("));
    }
    if widened {
        pieces.extend([
            Piece::Sql("CAST("),
            Piece::Operand(0),
            Piece::Sql(" AS BIGNUMERIC)"),
            Piece::Sql(operator_sql(operator)),
            Piece::Operand(1),
        ]);
    } else {
        pieces.extend(plain);
    }
    if rounds {
        pieces.extend([
            Piece::Sql(", "),
            Piece::Number(result.scale.into()),
            Piece::Sql(")"),
        ]);
    }
    if narrows {
        pieces.push(Piece::Sql(" AS NUMERIC)"));
    } else if widens {
        pieces.push(Piece::Sql(" AS BIGNUMERIC)"));
    }
    Some(pieces)
}

/// The type BigQuery's own operator answers in.
pub(crate) fn own_type(left: DecimalType, right: DecimalType) -> DecimalType {
    if fits_numeric(left) && fits_numeric(right) {
        NUMERIC
    } else {
        BIGNUMERIC
    }
}
