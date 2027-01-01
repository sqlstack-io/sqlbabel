//! `whole_divide`: DuckDB's SQL for a divide cut to a whole number, and for what it leaves.

use sqlbabel_tree::operations::main::exact::exact_decimal::exact_decimal;
use sqlbabel_tree::operations::main::exact::exact_quotient::exact_quotient;
use sqlbabel_tree::operations::main::exact::holds_whole::holds_whole;
use sqlbabel_tree::operations::main::sql::signed_remainder::signed_remainder;
use sqlbabel_tree::operations::models::{DecimalType, NumberType, RemainderSign};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::{cast, own_type, whole_to_decimal};

/// The most digits a DuckDB decimal holds.
const MAX_PRECISION: u8 = 38;

/// `//` cuts whole numbers and fails past the wider side's type. Between decimals it is a divide in floating point, so there the dividend without its remainder is divided, which comes out even.
pub(crate) fn whole_divide(
    dividend: NumberType,
    divisor: NumberType,
    result: NumberType,
) -> Option<Vec<Piece>> {
    if let (NumberType::Whole(left), NumberType::Whole(right), NumberType::Whole(result)) =
        (dividend, divisor, result)
    {
        let own = own_type(left, right)?;
        let plain = vec![Piece::Operand(0), Piece::Sql(" // "), Piece::Operand(1)];
        if own == result {
            return Some(plain);
        }
        if result.bits > own.bits && holds_whole(result, left) {
            let mut widened = cast(vec![Piece::Operand(0)], result)?;
            widened.extend([Piece::Sql(" // "), Piece::Operand(1)]);
            return (own_type(result, right)? == result).then_some(widened);
        }
        return cast(plain, result);
    }
    let (left, right) = (exact_decimal(dividend)?, exact_decimal(divisor)?);
    lined_up(left, right)?;
    if exact_quotient(left, right)?.precision > MAX_PRECISION {
        return None;
    }
    let mut pieces = vec![Piece::Sql("decimal_division(")];
    pieces.extend(as_decimal(0, dividend, left));
    pieces.push(Piece::Sql(" - "));
    pieces.extend(own_remainder(dividend, divisor)?);
    pieces.push(Piece::Sql(", "));
    pieces.extend(as_decimal(1, divisor, right));
    pieces.push(Piece::Sql(", 0)"));
    cast_to(pieces, result)
}

/// `%` has the dividend's sign.
pub(crate) fn remainder(
    dividend: NumberType,
    divisor: NumberType,
    result: NumberType,
    sign: RemainderSign,
) -> Option<Vec<Piece>> {
    let own = match (dividend, divisor) {
        (NumberType::Whole(left), NumberType::Whole(right)) => {
            NumberType::Whole(own_type(left, right)?)
        }
        _ => NumberType::Decimal(lined_up(exact_decimal(dividend)?, exact_decimal(divisor)?)?),
    };
    let answer = signed_remainder(
        sign,
        own_remainder(dividend, divisor)?,
        vec![Piece::Operand(1)],
    )?;
    if own == result && sign == RemainderSign::Dividend {
        return Some(answer);
    }
    cast_to(answer, result)
}

/// Two whole numbers as they are, and otherwise two decimals.
fn own_remainder(dividend: NumberType, divisor: NumberType) -> Option<Vec<Piece>> {
    if let (NumberType::Whole(_), NumberType::Whole(_)) = (dividend, divisor) {
        return Some(vec![
            Piece::Operand(0),
            Piece::Sql(" % "),
            Piece::Operand(1),
        ]);
    }
    let mut pieces = as_decimal(0, dividend, exact_decimal(dividend)?);
    pieces.push(Piece::Sql(" % "));
    pieces.extend(as_decimal(1, divisor, exact_decimal(divisor)?));
    Some(pieces)
}

fn as_decimal(position: usize, kind: NumberType, decimal: DecimalType) -> Vec<Piece> {
    match kind {
        NumberType::Decimal(_) => vec![Piece::Operand(position)],
        NumberType::Whole(_) => whole_to_decimal(decimal)
            .into_iter()
            .map(|piece| match piece {
                Piece::Operand(_) => Piece::Operand(position),
                other => other,
            })
            .collect(),
    }
}

/// The type `%` answers in, which holds both sides. Past 38 digits DuckDB answers in floating point instead.
fn lined_up(dividend: DecimalType, divisor: DecimalType) -> Option<DecimalType> {
    let whole = |side: DecimalType| side.precision.checked_sub(side.scale);
    let scale = dividend.scale.max(divisor.scale);
    let precision = whole(dividend)?.max(whole(divisor)?).checked_add(scale)?;
    (precision <= MAX_PRECISION).then_some(DecimalType { precision, scale })
}

fn cast_to(value: Vec<Piece>, kind: NumberType) -> Option<Vec<Piece>> {
    let decimal = match kind {
        NumberType::Whole(whole) => return cast(value, whole),
        NumberType::Decimal(decimal) if decimal.precision <= MAX_PRECISION => decimal,
        NumberType::Decimal(_) => return None,
    };
    let mut pieces: Vec<Piece> = Vec::new();
    for piece in whole_to_decimal(decimal) {
        match piece {
            Piece::Operand(_) => pieces.extend(value.iter().copied()),
            other => pieces.push(other),
        }
    }
    Some(pieces)
}
