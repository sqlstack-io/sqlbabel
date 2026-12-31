//! `arithmetic`: PostgreSQL's SQL for an add, a subtract or a multiply of two decimals.

use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::main::sql::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{DecimalType, Operator};
use sqlbabel_tree::writing::models::Piece;

/// PostgreSQL's own operator keeps every digit, so any other type needs one rounding.
pub(crate) fn arithmetic(
    operator: Operator,
    left: DecimalType,
    right: DecimalType,
    result: DecimalType,
) -> Option<Vec<Piece>> {
    let own = vec![
        Piece::Operand(0),
        Piece::Sql(operator_sql(operator)),
        Piece::Operand(1),
    ];
    Some(if exact_result(operator, left, right)? == result {
        own
    } else {
        cast(own, result)
    })
}

/// `value` as an exact number of `kind`.
fn cast(value: Vec<Piece>, kind: DecimalType) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.extend([
        Piece::Sql(" AS NUMERIC("),
        Piece::Number(kind.precision.into()),
        Piece::Sql(","),
        Piece::Number(kind.scale.into()),
        Piece::Sql("))"),
    ]);
    pieces
}
