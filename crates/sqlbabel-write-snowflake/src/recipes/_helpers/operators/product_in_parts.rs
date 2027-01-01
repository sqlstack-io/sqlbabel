//! `product_in_parts`: Snowflake's SQL for a multiply that needs more than 38 digits before it is rounded.

use sqlbabel_tree::operations::models::DecimalType;
use sqlbabel_tree::writing::models::Piece;

/// The most digits a Snowflake number holds.
const MAX_PRECISION: u8 = 38;
/// The most of them after the point.
const MAX_SCALE: u8 = 37;

/// The whole and the decimal part of each side are multiplied on their own, which 38 digits hold. All four products have the same sign, so each is cut at the wanted decimals and only what was cut off is added up and rounded, once. `None` when a product still needs more than 38 digits.
pub(crate) fn product_in_parts(
    left: DecimalType,
    right: DecimalType,
    result: DecimalType,
) -> Option<Vec<Piece>> {
    let scale = left.scale.checked_add(right.scale)?;
    let widest = scale
        .max(whole(left).checked_add(right.scale)?)
        .max(whole(right).checked_add(left.scale)?);
    if widest > MAX_PRECISION || scale > MAX_SCALE || result.scale == 0 || scale <= result.scale {
        return None;
    }
    let mut kept = vec![Piece::Sql("CAST(")];
    let mut middle = vec![(left.scale, product(fraction(0), whole_part(1)))];
    if right.scale <= result.scale {
        kept.extend(product(whole_part(0), vec![Piece::Operand(1)]));
    } else {
        kept.extend(product(whole_part(0), whole_part(1)));
        middle.push((right.scale, product(whole_part(0), fraction(1))));
    }
    let mut cut: Vec<Piece> = Vec::new();
    for (decimals, one) in middle {
        kept.push(Piece::Sql(" + "));
        if decimals <= result.scale {
            kept.extend(one);
            continue;
        }
        kept.push(Piece::Sql("trunc("));
        kept.extend(one.clone());
        kept.extend([
            Piece::Sql(", "),
            Piece::Number(result.scale.into()),
            Piece::Sql(")"),
        ]);
        cut.push(Piece::Sql("("));
        cut.extend(one);
        cut.push(Piece::Sql(") % "));
        cut.extend(last_decimal(result.scale));
        cut.push(Piece::Sql(" + "));
    }
    kept.push(Piece::Sql(" + round("));
    kept.extend(cut);
    kept.extend(product(every_decimal(scale), fraction(1)));
    kept.extend([
        Piece::Sql(", "),
        Piece::Number(result.scale.into()),
        Piece::Sql(") AS NUMBER("),
        Piece::Number(result.precision.into()),
        Piece::Sql(","),
        Piece::Number(result.scale.into()),
        Piece::Sql("))"),
    ]);
    Some(kept)
}

fn product(left: Vec<Piece>, right: Vec<Piece>) -> Vec<Piece> {
    let mut pieces = left;
    pieces.push(Piece::Sql(" * "));
    pieces.extend(right);
    pieces
}

fn whole_part(operand: usize) -> Vec<Piece> {
    vec![
        Piece::Sql("trunc("),
        Piece::Operand(operand),
        Piece::Sql(")"),
    ]
}

/// What is after the point, with the operand's sign.
fn fraction(operand: usize) -> Vec<Piece> {
    vec![
        Piece::Sql("("),
        Piece::Operand(operand),
        Piece::Sql(" % 1)"),
    ]
}

/// The left side's fraction with as many decimals as the product has, so that Snowflake keeps them all.
fn every_decimal(scale: u8) -> Vec<Piece> {
    vec![
        Piece::Sql("CAST("),
        Piece::Operand(0),
        Piece::Sql(" % 1 AS NUMBER("),
        Piece::Number(scale.into()),
        Piece::Sql(","),
        Piece::Number(scale.into()),
        Piece::Sql("))"),
    ]
}

/// One in the last of `scale` decimals.
fn last_decimal(scale: u8) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("0.")];
    pieces.extend((1..scale).map(|_| Piece::Sql("0")));
    pieces.push(Piece::Sql("1"));
    pieces
}

fn whole(kind: DecimalType) -> u8 {
    kind.precision.saturating_sub(kind.scale)
}
