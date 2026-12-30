//! `product_in_parts`: Databricks's SQL for a multiply that needs more than 38 digits before it is rounded.

use sqlbabel_tree::operations::models::DecimalType;
use sqlbabel_tree::writing::models::Piece;

/// The most digits a Databricks decimal holds.
const MAX_PRECISION: u8 = 38;

/// The whole and the decimal part of each side are multiplied on their own, as whole numbers of last decimals, which 38 digits hold. The products have the same sign, and only the one of the two decimal parts has more decimals than are wanted, so rounding that one rounds the answer once. `None` when either side has more decimals than are wanted, or a product still needs more than 38 digits.
pub(crate) fn product_in_parts(
    left: DecimalType,
    right: DecimalType,
    result: DecimalType,
) -> Option<Vec<Piece>> {
    let scale = left.scale.checked_add(right.scale)?;
    let widest = scale
        .max(whole(left).checked_add(right.scale)?)
        .max(whole(right).checked_add(result.scale)?);
    if widest > MAX_PRECISION || left.scale.max(right.scale) > result.scale || scale <= result.scale
    {
        return None;
    }
    let mut pieces = vec![Piece::Sql("CAST(CONCAT(")];
    pieces.extend(whole_part(0));
    pieces.push(Piece::Sql(" * "));
    pieces.extend(moved(1, "", result.scale));
    pieces.push(Piece::Sql(" + "));
    pieces.extend(moved(0, " % 1", result.scale));
    pieces.push(Piece::Sql(" * "));
    pieces.extend(whole_part(1));
    pieces.push(Piece::Sql(" + CAST(CONCAT("));
    pieces.extend(moved(0, " % 1", left.scale));
    pieces.push(Piece::Sql(" * "));
    pieces.extend(moved(1, " % 1", right.scale));
    pieces.extend([
        Piece::Sql(", 'E-"),
        Piece::Number(scale.saturating_sub(result.scale).into()),
        Piece::Sql("') AS DECIMAL(38,0)), 'E-"),
        Piece::Number(result.scale.into()),
        Piece::Sql("') AS DECIMAL("),
        Piece::Number(result.precision.into()),
        Piece::Sql(","),
        Piece::Number(result.scale.into()),
        Piece::Sql("))"),
    ]);
    Some(pieces)
}

fn whole_part(operand: usize) -> Vec<Piece> {
    vec![
        Piece::Sql("CAST("),
        Piece::Operand(operand),
        Piece::Sql(" - "),
        Piece::Operand(operand),
        Piece::Sql(" % 1 AS DECIMAL(38,0))"),
    ]
}

/// The operand, or what is after its point, moved `shift` places to the left as a whole number.
fn moved(operand: usize, part: &'static str, shift: u8) -> Vec<Piece> {
    vec![
        Piece::Sql("CAST(CONCAT("),
        Piece::Operand(operand),
        Piece::Sql(part),
        Piece::Sql(", 'E"),
        Piece::Number(shift.into()),
        Piece::Sql("') AS DECIMAL(38,0))"),
    ]
}

fn whole(kind: DecimalType) -> u8 {
    kind.precision.saturating_sub(kind.scale)
}
