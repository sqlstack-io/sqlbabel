//! `exact_divide`: ClickHouse's SQL for an exact divide.

use sqlbabel_tree::operations::main::exact::settled_decimals::settled_decimals;
use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// What stands before and after the digits of a negative number of 128 bits.
pub(crate) const LONG: (&str, &str) = ("toInt128('-", "')");
/// The most digits `divideDecimal` answers in.
const MAX_PRECISION: u8 = 76;

/// `divideDecimal` drops the decimals past the ones asked for. One extra decimal is enough to round halves away from zero. Halves to even need one more than settles them, to tell a half from just past it. `None` when that needs more than 76 digits.
pub(crate) fn exact_divide(
    dividend: DecimalType,
    divisor: DecimalType,
    result: DecimalType,
    rounding: Rounding,
) -> Option<Vec<Piece>> {
    let (extra, start, end) = match rounding {
        Rounding::HalfAwayFromZero => (1, "round(divideDecimal(", true),
        Rounding::Down | Rounding::Up => return None,
        Rounding::TowardZero => (0, "divideDecimal(", false),
        Rounding::HalfToEven => (
            settled_decimals(dividend, divisor, result.scale)?
                .checked_sub(result.scale)?
                .checked_add(1)?,
            "roundBankers(divideDecimal(",
            true,
        ),
    };
    let digits = dividend
        .precision
        .checked_sub(dividend.scale)?
        .checked_add(divisor.scale)?
        .checked_add(result.scale)?
        .checked_add(extra)?;
    if digits > MAX_PRECISION {
        return None;
    }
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

/// Zero as a `kind`, so that nothing beside it changes type.
pub(crate) fn zero(kind: DecimalType) -> Vec<Piece> {
    cast(vec![Piece::Number(0)], kind.precision, kind.scale)
}
