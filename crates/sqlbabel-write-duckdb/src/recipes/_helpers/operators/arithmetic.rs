//! `arithmetic`: DuckDB's SQL for an add, a subtract or a multiply of two decimals.

use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::main::sql::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{DecimalType, Operator};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::operators::product_in_parts::product_in_parts;

/// The most digits a DuckDB decimal holds.
const MAX_PRECISION: u8 = 38;
/// The most digits DuckDB multiplies in 64 bits, which it stays in when both sides fit.
const SMALL_PRECISION: u8 = 18;

/// DuckDB's own operator keeps every decimal, so any other type needs one rounding. When it would multiply in too few digits, the left side is widened. Decimals the answer never has are left out of its type. `None` when every decimal of an answer of the wanted type needs more than 38 digits.
pub(crate) fn arithmetic(
    operator: Operator,
    left: DecimalType,
    right: DecimalType,
    result: DecimalType,
) -> Option<Vec<Piece>> {
    let exact = exact_result(operator, left, right)?;
    let scale = result.scale.min(exact.scale);
    let result = DecimalType {
        precision: whole(result).checked_add(scale)?,
        scale,
    };
    if result.precision > MAX_PRECISION {
        return None;
    }
    let small = operator == Operator::Multiply
        && left.precision.max(right.precision) <= SMALL_PRECISION
        && exact.scale < SMALL_PRECISION;
    let own = DecimalType {
        precision: exact.precision.min(if small {
            SMALL_PRECISION
        } else {
            MAX_PRECISION
        }),
        scale: exact.scale,
    };
    let needed = whole(result).min(whole(exact)).checked_add(exact.scale)?;
    if needed > MAX_PRECISION {
        return (operator == Operator::Multiply)
            .then(|| product_in_parts(left, right, result))
            .flatten();
    }
    let plain = || {
        vec![
            Piece::Operand(0),
            Piece::Sql(operator_sql(operator)),
            Piece::Operand(1),
        ]
    };
    if own == result {
        return Some(plain());
    }
    let wide = DecimalType {
        precision: exact.precision,
        scale: left.scale,
    };
    Some(cast(
        if small && needed > SMALL_PRECISION && exact.precision > SMALL_PRECISION {
            widened(operator, wide)
        } else {
            plain()
        },
        result,
    ))
}

/// The left side as `left`, then the operator and the right side.
fn widened(operator: Operator, left: DecimalType) -> Vec<Piece> {
    let mut pieces = cast(vec![Piece::Operand(0)], left);
    pieces.extend([Piece::Sql(operator_sql(operator)), Piece::Operand(1)]);
    pieces
}

fn whole(kind: DecimalType) -> u8 {
    kind.precision.saturating_sub(kind.scale)
}

/// `value` as an exact number of `kind`.
fn cast(value: Vec<Piece>, kind: DecimalType) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.extend([
        Piece::Sql(" AS DECIMAL("),
        Piece::Number(kind.precision.into()),
        Piece::Sql(","),
        Piece::Number(kind.scale.into()),
        Piece::Sql("))"),
    ]);
    pieces
}
