//! `product_in_parts`: DuckDB's SQL for a multiply that needs more than 38 digits before it is rounded.

use sqlbabel_tree::operations::models::DecimalType;
use sqlbabel_tree::writing::models::Piece;

/// The most digits a DuckDB decimal holds.
const MAX_PRECISION: u8 = 38;
/// The most of them after the point.
const MAX_SCALE: u8 = 38;
/// The digits DuckDB counts for a whole number written in a query. A remainder whose two sides do not fit in 38 digits together is silently floating point.
const WRITTEN_DIGITS: u8 = 10;

/// The whole and the decimal part of each side are multiplied on their own, which 38 digits hold. All four products have the same sign, so each is cut at the wanted decimals and only what was cut off is added up and rounded, once. The product of the two decimal parts is cut only when it fills all 38 decimals, which leaves no digit for a sum that reaches one. `None` when a product still needs more than 38 digits.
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
    let mut middle = vec![(left.scale, product(fraction(0, left), whole_part(1)))];
    if right.scale <= result.scale {
        kept.extend(product(whole_part(0), vec![Piece::Operand(1)]));
    } else {
        kept.extend(product(whole_part(0), whole_part(1)));
        middle.push((right.scale, product(whole_part(0), fraction(1, right))));
    }
    let mut cut: Vec<Piece> = Vec::new();
    for (decimals, one) in middle {
        kept.push(Piece::Sql(" + "));
        if decimals <= result.scale {
            kept.extend(one);
            continue;
        }
        kept.extend(cut_at(result.scale, one.clone()));
        cut.extend(cut_off(result.scale, one));
        cut.push(Piece::Sql(" + "));
    }
    let mut last = product(fraction(0, left), fraction(1, right));
    if scale == MAX_SCALE && !cut.is_empty() {
        kept.push(Piece::Sql(" + "));
        kept.extend(cut_at(result.scale, last.clone()));
        let cut_last = cut_at(result.scale, last.clone());
        last.insert(0, Piece::Sql("("));
        last.push(Piece::Sql(" - "));
        last.extend(cut_last);
        last.push(Piece::Sql(")"));
    }
    kept.push(Piece::Sql(" + round("));
    kept.extend(cut);
    kept.extend(last);
    kept.extend([
        Piece::Sql(", "),
        Piece::Number(result.scale.into()),
        Piece::Sql(") AS DECIMAL("),
        Piece::Number(result.precision.into()),
        Piece::Sql(","),
        Piece::Number(result.scale.into()),
        Piece::Sql("))"),
    ]);
    Some(kept)
}

/// `value` without what is after `scale` decimals.
fn cut_at(scale: u8, value: Vec<Piece>) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("trunc(")];
    pieces.extend(value);
    pieces.extend([
        Piece::Sql(", "),
        Piece::Number(scale.into()),
        Piece::Sql(")"),
    ]);
    pieces
}

/// What `cut_at` leaves out.
fn cut_off(scale: u8, value: Vec<Piece>) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("(")];
    pieces.extend(value);
    pieces.push(Piece::Sql(") % "));
    pieces.extend(last_decimal(scale));
    pieces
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
fn fraction(operand: usize, kind: DecimalType) -> Vec<Piece> {
    let one = if kind.scale > MAX_PRECISION - WRITTEN_DIGITS {
        " % 1.0)"
    } else {
        " % 1)"
    };
    vec![Piece::Sql("("), Piece::Operand(operand), Piece::Sql(one)]
}

/// One in the last of `scale` decimals. No zero before the point: with one, DuckDB takes 38 decimals for floating point.
fn last_decimal(scale: u8) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql(".")];
    pieces.extend((1..scale).map(|_| Piece::Sql("0")));
    pieces.push(Piece::Sql("1"));
    pieces
}

fn whole(kind: DecimalType) -> u8 {
    kind.precision.saturating_sub(kind.scale)
}
