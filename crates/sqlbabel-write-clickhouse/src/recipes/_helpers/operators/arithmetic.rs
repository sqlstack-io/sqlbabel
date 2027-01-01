//! `arithmetic`: ClickHouse's SQL for an add, a subtract or a multiply of two decimals.

use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::main::sql::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{DecimalType, Operator};
use sqlbabel_tree::writing::models::Piece;

/// The most digits a decimal holds without wrapping round in signed 128 bits.
const MAX_PRECISION: u8 = 38;
/// The most digits a decimal holds in 256 bits.
const WIDE_PRECISION: u8 = 76;

/// ClickHouse's own operator keeps every decimal, but in 128 bits it can wrap round to a wrong number without an error. It is used alone only when no value of these types can do that. Otherwise the left side is widened to 256 bits, which holds every step. `None` when it does not.
pub(crate) fn arithmetic(
    operator: Operator,
    left: DecimalType,
    right: DecimalType,
    result: DecimalType,
) -> Option<Vec<Piece>> {
    let exact = exact_result(operator, left, right)?;
    let stored = stored_digits(left.precision.max(right.precision))?;
    let own = DecimalType {
        precision: stored,
        scale: exact.scale,
    };
    if own == result && (stored < MAX_PRECISION || exact.precision <= MAX_PRECISION) {
        return Some(own_operator(operator));
    }
    let value = if exact.precision <= stored {
        own_operator(operator)
    } else {
        let wide = DecimalType {
            precision: WIDE_PRECISION,
            scale: left.scale,
        };
        if exact.precision > WIDE_PRECISION {
            return None;
        }
        widened(operator, wide)
    };
    let value = if result.scale < exact.scale {
        let mut rounded = vec![Piece::Sql("round(")];
        rounded.extend(value);
        rounded.extend([
            Piece::Sql(", "),
            Piece::Number(result.scale.into()),
            Piece::Sql(")"),
        ]);
        rounded
    } else {
        value
    };
    Some(cast(value, result))
}

/// ClickHouse's own operator on 38-digit types, which can wrap round. `None` for any other answer.
pub(crate) fn wrapping_arithmetic(
    operator: Operator,
    left: DecimalType,
    right: DecimalType,
    result: DecimalType,
) -> Option<Vec<Piece>> {
    let own = result.precision == MAX_PRECISION
        && result.scale == exact_result(operator, left, right)?.scale
        && left.precision.max(right.precision) <= MAX_PRECISION;
    own.then(|| own_operator(operator))
}

fn own_operator(operator: Operator) -> Vec<Piece> {
    vec![
        Piece::Operand(0),
        Piece::Sql(operator_sql(operator)),
        Piece::Operand(1),
    ]
}

/// The digits of the storage a decimal of `digits` digits takes.
pub(crate) fn stored_digits(digits: u8) -> Option<u8> {
    [9, 18, MAX_PRECISION, WIDE_PRECISION]
        .into_iter()
        .find(|stored| digits <= *stored)
}

/// The left side as `left`, then the operator and the right side.
fn widened(operator: Operator, left: DecimalType) -> Vec<Piece> {
    let mut pieces = cast(vec![Piece::Operand(0)], left);
    pieces.extend([Piece::Sql(operator_sql(operator)), Piece::Operand(1)]);
    pieces
}

/// `value` as an exact number of `kind`.
pub(crate) fn cast(value: Vec<Piece>, kind: DecimalType) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.extend([
        Piece::Sql(", 'Nullable(Decimal("),
        Piece::Number(kind.precision.into()),
        Piece::Sql(","),
        Piece::Number(kind.scale.into()),
        Piece::Sql("))')"),
    ]);
    pieces
}
