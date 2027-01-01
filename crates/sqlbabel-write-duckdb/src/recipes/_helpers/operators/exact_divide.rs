//! `exact_divide`: DuckDB's SQL for an exact divide.

use sqlbabel_tree::operations::main::exact::settled_decimals::settled_decimals;
use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// What stands before and after the digits of a negative number of 128 bits.
pub(crate) const LONG: (&str, &str) = ("CAST('-", "' AS HUGEINT)");
/// The most digits a DuckDB decimal holds.
const MAX_PRECISION: u8 = 38;
/// Every zero a decimal of that size can start with.
const ZEROS: &str = "00000000000000000000000000000000000000";

/// `decimal_division` rounds halves to even. Moving the dividend away from zero, by less than any other answer's distance from a half, turns only the halves. Cutting off instead keeps enough decimals that rounding cannot reach the next one. When fewer decimals than the dividend has past the divisor are asked for, DuckDB writes the divisor with zeros for the rest. `None` when any of these needs more than 38 digits.
pub(crate) fn exact_divide(
    dividend: DecimalType,
    divisor: DecimalType,
    result: DecimalType,
    rounding: Rounding,
) -> Option<Vec<Piece>> {
    let whole = dividend
        .precision
        .checked_sub(dividend.scale)?
        .checked_add(divisor.scale)?;
    let (start, value, decimals, end) = match rounding {
        Rounding::HalfAwayFromZero => {
            let extra = result
                .scale
                .checked_add(divisor.scale)?
                .checked_sub(dividend.scale)?
                .checked_add(1)?;
            let precision = dividend.precision.checked_add(extra)?;
            if precision > MAX_PRECISION || divisor.precision >= MAX_PRECISION {
                return None;
            }
            let value = past_a_half(precision, dividend.scale.checked_add(extra)?)?;
            (
                "decimal_division(",
                value,
                result.scale,
                vec![Piece::Sql(")")],
            )
        }
        Rounding::Down | Rounding::Up => return None,
        Rounding::TowardZero => (
            "trunc(decimal_division(",
            cast(vec![Piece::Operand(0)], dividend.precision, dividend.scale),
            settled_decimals(dividend, divisor, result.scale)?,
            vec![
                Piece::Sql("), "),
                Piece::Number(result.scale.into()),
                Piece::Sql(")"),
            ],
        ),
        Rounding::HalfToEven => (
            "decimal_division(",
            cast(vec![Piece::Operand(0)], dividend.precision, dividend.scale),
            result.scale,
            vec![Piece::Sql(")")],
        ),
    };
    let divisor_zeros = dividend
        .scale
        .saturating_sub(divisor.scale)
        .saturating_sub(decimals);
    if whole.checked_add(decimals)? > MAX_PRECISION
        || divisor.precision.checked_add(divisor_zeros)? > MAX_PRECISION
    {
        return None;
    }
    let mut divide = vec![Piece::Sql(start)];
    divide.extend(value);
    divide.push(Piece::Sql(", "));
    divide.extend(cast(
        vec![Piece::Operand(1)],
        divisor.precision,
        divisor.scale,
    ));
    divide.extend([Piece::Sql(", "), Piece::Number(decimals.into())]);
    divide.extend(end);
    Some(cast(divide, result.precision, result.scale))
}

/// The dividend moved away from zero by one in its last decimal, reading it once. No zero before the point: with one, DuckDB takes 38 decimals for floating point.
fn past_a_half(precision: u8, scale: u8) -> Option<Vec<Piece>> {
    let zeros = ZEROS.get(..usize::from(scale.checked_sub(1)?))?;
    let moved = cast(
        vec![
            Piece::Sql("v + sign(v) * ."),
            Piece::Sql(zeros),
            Piece::Number(1),
        ],
        precision,
        scale,
    );
    let mut pieces = vec![
        Piece::Sql("list_transform(["),
        Piece::Operand(0),
        Piece::Sql("], lambda v: "),
    ];
    pieces.extend(moved);
    pieces.push(Piece::Sql(")[1]"));
    Some(pieces)
}

/// `value` as an exact number of `precision` digits, `scale` of them after the point.
fn cast(value: Vec<Piece>, precision: u8, scale: u8) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.extend([
        Piece::Sql(" AS DECIMAL("),
        Piece::Number(precision.into()),
        Piece::Sql(","),
        Piece::Number(scale.into()),
        Piece::Sql("))"),
    ]);
    pieces
}

/// Zero as a `kind`, so that nothing beside it changes type.
pub(crate) fn zero(kind: DecimalType) -> Vec<Piece> {
    cast(vec![Piece::Number(0)], kind.precision, kind.scale)
}
