//! `long_divide`: DuckDB's SQL for a divide too wide for `decimal_division`.

use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// The most digits every `HUGEINT` holds.
const MAX_PRECISION: u8 = 38;
/// Every zero a last decimal can start with.
const ZEROS: &str = "00000000000000000000000000000000000000";

/// Divides into a whole number of last decimals and rounds by the remainder. DuckDB answers NULL for a whole number over zero, so zero raises its own error. `None` when a step could need more digits than a `HUGEINT` holds.
pub(crate) fn long_divide(
    dividend: DecimalType,
    divisor: DecimalType,
    result: DecimalType,
    rounding: Rounding,
) -> Option<Vec<Piece>> {
    if rounding != Rounding::HalfAwayFromZero {
        return None;
    }
    let added = result
        .scale
        .checked_add(divisor.scale)?
        .checked_sub(dividend.scale)?;
    let (mut pieces, end) = if dividend.precision.checked_add(added)? <= MAX_PRECISION {
        let mut pieces = vec![Piece::Sql("list_transform([{n: ")];
        pieces.extend(whole(0, dividend));
        pieces.extend([
            Piece::Sql(" * "),
            power(added),
            Piece::Sql("::HUGEINT, d: "),
        ]);
        pieces.extend(whole(1, divisor));
        pieces.push(Piece::Sql("}], lambda v: CASE WHEN v.d = 0 AND v.n IS NOT NULL THEN error('Division by zero') ELSE CAST(CAST(v.n // v.d"));
        (pieces, ")) END)[1]")
    } else if divisor.precision.checked_add(added)? <= MAX_PRECISION {
        let mut pieces = vec![Piece::Sql("list_transform(list_transform([{n: ")];
        pieces.extend(whole(0, dividend));
        pieces.push(Piece::Sql(", d: "));
        pieces.extend(whole(1, divisor));
        pieces.extend([
            Piece::Sql("}], lambda v: {d: v.d, q: CASE WHEN v.d = 0 AND v.n IS NOT NULL THEN error('Division by zero') ELSE v.n // v.d END, n: v.n % v.d * "),
            power(added),
            Piece::Sql("::HUGEINT}), lambda v: CAST(CAST(v.q * "),
            power(added),
            Piece::Sql("::HUGEINT + v.n // v.d"),
        ]);
        (pieces, ")))[1]")
    } else {
        return None;
    };
    pieces.push(Piece::Sql(" + CASE WHEN abs(v.n % v.d) >= abs(v.d) - abs(v.n % v.d) THEN sign(v.n) * sign(v.d) ELSE 0 END AS DECIMAL(38,0)) * "));
    pieces.extend(last_decimal(result.scale)?);
    pieces.extend([
        Piece::Sql(" AS DECIMAL("),
        Piece::Number(result.precision.into()),
        Piece::Sql(","),
        Piece::Number(result.scale.into()),
        Piece::Sql(end),
    ]);
    Some(pieces)
}

/// An operand without its point.
fn whole(operand: usize, kind: DecimalType) -> [Piece; 7] {
    [
        Piece::Sql("CAST(replace(CAST(CAST("),
        Piece::Operand(operand),
        Piece::Sql(" AS DECIMAL("),
        Piece::Number(kind.precision.into()),
        Piece::Sql(","),
        Piece::Number(kind.scale.into()),
        Piece::Sql(")) AS VARCHAR), '.', '') AS HUGEINT)"),
    ]
}

/// Ten to the power of `zeros`.
fn power(zeros: u8) -> Piece {
    Piece::Number(10_u128.saturating_pow(zeros.into()))
}

/// One in the last of `scale` decimals.
fn last_decimal(scale: u8) -> Option<[Piece; 3]> {
    let (start, zeros) = match scale.checked_sub(1) {
        Some(zeros) => ("0.", zeros),
        None => ("", 0),
    };
    Some([
        Piece::Sql(start),
        Piece::Sql(ZEROS.get(..usize::from(zeros))?),
        Piece::Number(1),
    ])
}
