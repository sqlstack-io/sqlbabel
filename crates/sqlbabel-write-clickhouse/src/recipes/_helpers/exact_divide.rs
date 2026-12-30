//! `exact_divide`: ClickHouse's SQL for an exact divide.

use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// `divideDecimal` drops the decimals past the ones asked for. One extra decimal is enough to round the rest.
pub(crate) fn exact_divide(
    dividend: DecimalType,
    divisor: DecimalType,
    result: DecimalType,
    rounding: Rounding,
) -> Option<Vec<Piece>> {
    let (extra, start, end) = match rounding {
        Rounding::HalfAwayFromZero => (1, "round(divideDecimal(", true),
        Rounding::TowardZero => (0, "divideDecimal(", false),
        Rounding::HalfToEven => return None,
    };
    let mut divide = vec![Piece::Sql(start)];
    divide.extend(cast(
        vec![Piece::Operand(0)],
        dividend.precision,
        dividend.scale,
    ));
    divide.push(Piece::Sql(", "));
    divide.extend(cast(
        vec![Piece::Operand(1)],
        divisor.precision,
        divisor.scale,
    ));
    divide.extend([
        Piece::Sql(", "),
        Piece::Number(result.scale.checked_add(extra)?.into()),
        Piece::Sql(")"),
    ]);
    if end {
        divide.extend([
            Piece::Sql(", "),
            Piece::Number(result.scale.into()),
            Piece::Sql(")"),
        ]);
    }
    Some(cast(divide, result.precision, result.scale))
}

/// ClickHouse's own divide, which fails on zero even when the dividend is NULL. It keeps the dividend's decimals, and `None` stands for the types it does not accept or answer in.
pub(crate) fn own_divide(
    dividend: DecimalType,
    divisor: DecimalType,
    result: DecimalType,
) -> Option<Vec<Piece>> {
    if result.scale != dividend.scale || divisor.scale > dividend.scale {
        return None;
    }
    let mut divide = cast(vec![Piece::Operand(0)], dividend.precision, dividend.scale);
    divide.push(Piece::Sql(" / "));
    divide.extend(cast(
        vec![Piece::Operand(1)],
        divisor.precision,
        divisor.scale,
    ));
    Some(cast(divide, result.precision, result.scale))
}

/// `value` as an exact number of `precision` digits, `scale` of them after the point.
fn cast(value: Vec<Piece>, precision: u8, scale: u8) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.extend([
        Piece::Sql(", 'Nullable(Decimal("),
        Piece::Number(precision.into()),
        Piece::Sql(","),
        Piece::Number(scale.into()),
        Piece::Sql("))')"),
    ]);
    pieces
}
