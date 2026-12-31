//! `arithmetic`: Databricks's SQL for an add, a subtract or a multiply of two decimals.

use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::main::sql::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{DecimalType, Operator};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::operators::product_in_parts::product_in_parts;

/// The most digits a Databricks decimal holds.
pub(crate) const MAX_PRECISION: u8 = 38;
/// The decimals an answer past that many digits still keeps, when it has them.
const KEPT_SCALE: u8 = 6;

/// Databricks's own operator when its answer has the wanted type, or keeps every decimal or the wanted ones, so that it is rounded once. Past 38 digits it gives up decimals. Then both sides are written as whole numbers of last decimals, whose answer is exact, and the point is put back. Decimals the answer never has are left out of its type. `None` when those need more than 38 digits.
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
    let own = own_type(operator, exact)?;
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
    let fits = |scale: u8| {
        whole(result)
            .min(whole(exact))
            .checked_add(scale)
            .is_some_and(|digits| digits <= MAX_PRECISION)
    };
    if (own.scale == exact.scale || own.scale == result.scale) && fits(own.scale) {
        return Some(cast(plain(), result));
    }
    if !fits(exact.scale) {
        return (operator == Operator::Multiply)
            .then(|| product_in_parts(left, right, result))
            .flatten();
    }
    let (left_shift, right_shift) = if operator == Operator::Multiply {
        (left.scale, right.scale)
    } else {
        (exact.scale, exact.scale)
    };
    let mut steps = vec![Piece::Sql("CONCAT(")];
    steps.extend(last_decimals(0, left_shift));
    steps.push(Piece::Sql(operator_sql(operator)));
    steps.extend(last_decimals(1, right_shift));
    steps.extend([
        Piece::Sql(", 'E-"),
        Piece::Number(exact.scale.into()),
        Piece::Sql("')"),
    ]);
    Some(cast(steps, result))
}

/// The type of Databricks's own answer, given the type that holds every digit.
fn own_type(operator: Operator, exact: DecimalType) -> Option<DecimalType> {
    let precision = exact
        .precision
        .checked_add(u8::from(operator == Operator::Multiply))?;
    if precision <= MAX_PRECISION {
        return Some(DecimalType {
            precision,
            scale: exact.scale,
        });
    }
    let whole = precision.checked_sub(exact.scale)?;
    Some(DecimalType {
        precision: MAX_PRECISION,
        scale: MAX_PRECISION
            .saturating_sub(whole)
            .max(exact.scale.min(KEPT_SCALE)),
    })
}

/// An operand moved `shift` places to the left, as a whole number.
fn last_decimals(operand: usize, shift: u8) -> Vec<Piece> {
    vec![
        Piece::Sql("CAST(CONCAT("),
        Piece::Operand(operand),
        Piece::Sql(", 'E"),
        Piece::Number(shift.into()),
        Piece::Sql("') AS DECIMAL(38,0))"),
    ]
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
