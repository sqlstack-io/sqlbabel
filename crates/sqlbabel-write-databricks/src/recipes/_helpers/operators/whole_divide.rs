//! `whole_divide`: Databricks's SQL for a divide cut to a whole number, and for what it leaves.

use sqlbabel_tree::operations::main::exact::exact_decimal::exact_decimal;
use sqlbabel_tree::operations::main::exact::exact_quotient::exact_quotient;
use sqlbabel_tree::operations::main::sql::signed_remainder::signed_remainder;
use sqlbabel_tree::operations::models::{DecimalType, NumberType, RemainderSign, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::main::column_type::column_type;

/// The most digits a Databricks decimal holds.
const MAX_PRECISION: u8 = 38;
/// The digits every one of which a BIGINT holds.
const BIGINT_DIGITS: u8 = 18;
/// The fewest decimals Databricks's own divide keeps.
const MIN_SCALE: u8 = 6;
/// What `DIV` answers in.
const BIGINT: NumberType = NumberType::Whole(WholeType {
    bits: 64,
    signed: true,
});

/// `DIV` cuts exactly but fails past a BIGINT. For a larger answer, the dividend without its remainder divides evenly. That is exact only while no step gives up decimals, which Databricks does without an error past 38 digits.
pub(crate) fn whole_divide(
    dividend: NumberType,
    divisor: NumberType,
    result: NumberType,
) -> Option<Vec<Piece>> {
    let wanted = stored(result)?;
    let (left, right) = (
        exact_decimal(stored(dividend)?)?,
        exact_decimal(stored(divisor)?)?,
    );
    let plain = vec![Piece::Operand(0), Piece::Sql(" DIV "), Piece::Operand(1)];
    let every = exact_quotient(left, right)?;
    if wanted == BIGINT {
        return Some(plain);
    }
    if every.precision <= BIGINT_DIGITS || matches!(wanted, NumberType::Whole(_)) {
        return cast(plain, wanted);
    }
    let whole = |side: DecimalType| side.precision.checked_sub(side.scale);
    let scale = left.scale.max(right.scale);
    let subtracted = whole(left)?
        .max(whole(right)?)
        .checked_add(1)?
        .checked_add(scale)?;
    if subtracted > MAX_PRECISION
        || every.precision.checked_add(1)?.checked_add(MIN_SCALE)? > MAX_PRECISION
    {
        return None;
    }
    let mut pieces = vec![Piece::Sql("(")];
    match stored(dividend)? {
        NumberType::Decimal(_) => pieces.push(Piece::Operand(0)),
        NumberType::Whole(_) => {
            pieces.extend(cast(vec![Piece::Operand(0)], NumberType::Decimal(left))?);
        }
    }
    pieces.push(Piece::Sql(" - "));
    pieces.extend(own_remainder());
    pieces.extend([Piece::Sql(") / "), Piece::Operand(1)]);
    cast(pieces, wanted)
}

/// `%` has the dividend's sign. Another one is worked out beside the divisor, which must not cost decimals. Only `pmod` wraps round as `pmod` does.
pub(crate) fn remainder(
    dividend: NumberType,
    divisor: NumberType,
    result: NumberType,
    sign: RemainderSign,
) -> Option<Vec<Piece>> {
    let (left_type, right_type, wanted) = (stored(dividend)?, stored(divisor)?, stored(result)?);
    let (left, right) = (beside_decimal(left_type)?, beside_decimal(right_type)?);
    let whole = |side: DecimalType| side.precision.checked_sub(side.scale);
    let scale = left.scale.max(right.scale);
    if sign != RemainderSign::Dividend
        && whole(right)?.checked_add(1)?.checked_add(scale)? > MAX_PRECISION
    {
        return None;
    }
    let own = match (left_type, right_type) {
        (NumberType::Whole(left), NumberType::Whole(right)) => {
            NumberType::Whole(if left.bits < right.bits { right } else { left })
        }
        _ => NumberType::Decimal(DecimalType {
            precision: whole(left)?.min(whole(right)?).checked_add(scale)?,
            scale,
        }),
    };
    if sign == RemainderSign::NegativeWhenBothAreOrWraps {
        return (own == wanted).then(|| {
            vec![
                Piece::Sql("pmod("),
                Piece::Operand(0),
                Piece::Sql(", "),
                Piece::Operand(1),
                Piece::Sql(")"),
            ]
        });
    }
    let answer = signed_remainder(sign, own_remainder(), vec![Piece::Operand(1)])?;
    if own == wanted && sign == RemainderSign::Dividend {
        return Some(answer);
    }
    cast(answer, wanted)
}

fn own_remainder() -> Vec<Piece> {
    vec![Piece::Operand(0), Piece::Sql(" % "), Piece::Operand(1)]
}

/// The decimal type `kind` takes beside a decimal. A BIGINT takes one digit more than it needs.
fn beside_decimal(kind: NumberType) -> Option<DecimalType> {
    if kind == BIGINT {
        return Some(DecimalType {
            precision: 20,
            scale: 0,
        });
    }
    exact_decimal(kind)
}

fn stored(kind: NumberType) -> Option<NumberType> {
    match kind {
        NumberType::Whole(whole) => column_type(whole),
        NumberType::Decimal(decimal) => (decimal.precision <= MAX_PRECISION).then_some(kind),
    }
}
