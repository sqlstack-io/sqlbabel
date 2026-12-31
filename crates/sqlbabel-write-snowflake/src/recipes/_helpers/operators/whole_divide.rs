//! `whole_divide`: Snowflake's SQL for a divide cut to a whole number, and for what it leaves.

use sqlbabel_tree::operations::main::exact::exact_quotient::exact_quotient;
use sqlbabel_tree::operations::main::sql::signed_remainder::signed_remainder;
use sqlbabel_tree::operations::models::{DecimalType, NumberType, RemainderSign};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::operators::exact_divide::own_scale;
use crate::recipes::main::column_type::column_type;

/// The most digits a Snowflake number holds.
const MAX_PRECISION: u8 = 38;
/// The fewest digits before the point that `MOD` answers with, where 38 allow them.
const LEAST_WHOLE: u8 = 2;

/// The dividend without its remainder divides evenly, so nothing is rounded. `TRUNC(a / b)` would cut a quotient that is already rounded, and can give the next whole number. `None` when the wanted type allows more digits than the divide holds beside its own decimals: it would fail on some answers that fit.
pub(crate) fn whole_divide(
    dividend: NumberType,
    divisor: NumberType,
    result: NumberType,
) -> Option<Vec<Piece>> {
    let (left, right) = (stored(dividend)?, stored(divisor)?);
    let wanted = stored(result)?;
    let decimals = own_scale(lined_up(left, right)?.scale);
    let every = exact_quotient(left, right)?.precision;
    let digits = every.min(wanted.precision.checked_sub(wanted.scale)?);
    if digits.checked_add(decimals)? > MAX_PRECISION {
        return None;
    }
    let mut pieces = vec![Piece::Sql("("), Piece::Operand(0), Piece::Sql(" - ")];
    pieces.extend(own_remainder());
    pieces.extend([Piece::Sql(") / "), Piece::Operand(1)]);
    cast(pieces, wanted)
}

/// `MOD` has the dividend's sign.
pub(crate) fn remainder(
    dividend: NumberType,
    divisor: NumberType,
    result: NumberType,
    sign: RemainderSign,
) -> Option<Vec<Piece>> {
    let own = lined_up(stored(dividend)?, stored(divisor)?)?;
    let wanted = stored(result)?;
    let answer = signed_remainder(sign, own_remainder(), vec![Piece::Operand(1)])?;
    if own == wanted && sign == RemainderSign::Dividend {
        return Some(answer);
    }
    cast(answer, wanted)
}

fn own_remainder() -> Vec<Piece> {
    vec![
        Piece::Sql("MOD("),
        Piece::Operand(0),
        Piece::Sql(", "),
        Piece::Operand(1),
        Piece::Sql(")"),
    ]
}

/// The type `MOD` answers in, which holds both sides and at least two digits before the point. It fails when that needs more than 38 digits, even for a small answer.
fn lined_up(dividend: DecimalType, divisor: DecimalType) -> Option<DecimalType> {
    let whole = |side: DecimalType| side.precision.checked_sub(side.scale);
    let scale = dividend.scale.max(divisor.scale);
    let precision = whole(dividend)?.max(whole(divisor)?).checked_add(scale)?;
    let least = LEAST_WHOLE.checked_add(scale)?.min(MAX_PRECISION);
    (precision <= MAX_PRECISION).then_some(DecimalType {
        precision: precision.max(least),
        scale,
    })
}

/// The decimal Snowflake holds `kind` in, or `None` when it has none.
pub(crate) fn stored(kind: NumberType) -> Option<DecimalType> {
    let kind = match kind {
        NumberType::Decimal(_) => kind,
        NumberType::Whole(whole) => column_type(whole)?,
    };
    match kind {
        NumberType::Decimal(decimal) if decimal.precision <= MAX_PRECISION => Some(decimal),
        _ => None,
    }
}

pub(crate) fn cast(value: Vec<Piece>, kind: DecimalType) -> Option<Vec<Piece>> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.extend([
        Piece::Sql(" AS NUMBER("),
        Piece::Number(kind.precision.into()),
        Piece::Sql(","),
        Piece::Number(kind.scale.into()),
        Piece::Sql("))"),
    ]);
    Some(pieces)
}
