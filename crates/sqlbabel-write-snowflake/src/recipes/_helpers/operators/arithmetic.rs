//! `arithmetic`: Snowflake's SQL for an add, a subtract or a multiply of two decimals.

use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::main::sql::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{DecimalType, Operator};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::operators::product_in_parts::product_in_parts;

/// The most digits a Snowflake number holds.
const MAX_PRECISION: u8 = 38;
/// The most of them after the point.
const MAX_SCALE: u8 = 37;
/// The fewest digits before the point in the sum of two sides with different decimals.
const FEWEST_WHOLE: u8 = 3;
/// Decimals a multiply keeps when neither side has more.
const MULTIPLIED_SCALE: u8 = 12;

/// Snowflake's own operator when its answer has the wanted type. Otherwise the answer is worked out with every decimal, or with the wanted ones, so that it is rounded once. Snowflake keeps a multiply's decimals up to either side's, so the left side is widened to ask for them all. Decimals the answer never has are left out of its type. `None` when that needs more than 38 digits.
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
    let own = own_scale(operator, left, right, exact.scale);
    let fewest = if operator != Operator::Multiply && left.scale != right.scale {
        FEWEST_WHOLE
    } else {
        0
    };
    let precision = whole(exact)
        .max(fewest)
        .checked_add(own)?
        .min(MAX_PRECISION);
    let own_type = DecimalType {
        precision,
        scale: own,
    };
    let plain = || {
        vec![
            Piece::Operand(0),
            Piece::Sql(operator_sql(operator)),
            Piece::Operand(1),
        ]
    };
    if own_type == result {
        return Some(plain());
    }
    let fits = |scale: u8| {
        whole(result)
            .min(whole(exact))
            .checked_add(scale)
            .is_some_and(|digits| digits <= MAX_PRECISION)
    };
    if (own == exact.scale || own == result.scale) && fits(own) {
        return Some(cast(plain(), result));
    }
    let wide = DecimalType {
        precision: left.precision.checked_add(right.scale)?,
        scale: exact.scale,
    };
    if wide.precision <= MAX_PRECISION && wide.scale <= MAX_SCALE && fits(wide.scale) {
        return Some(cast(widened(operator, wide), result));
    }
    (operator == Operator::Multiply)
        .then(|| product_in_parts(left, right, result))
        .flatten()
}

/// The decimals Snowflake's own operator keeps.
fn own_scale(operator: Operator, left: DecimalType, right: DecimalType, exact: u8) -> u8 {
    if operator == Operator::Multiply {
        exact.min(left.scale.max(right.scale).max(MULTIPLIED_SCALE))
    } else {
        exact
    }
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
        Piece::Sql(" AS NUMBER("),
        Piece::Number(kind.precision.into()),
        Piece::Sql(","),
        Piece::Number(kind.scale.into()),
        Piece::Sql("))"),
    ]);
    pieces
}
