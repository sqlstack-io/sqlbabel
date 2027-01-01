//! `whole`: Databricks's SQL for whole numbers.

use sqlbabel_tree::operations::main::exact::digits_of_whole::digits_of_whole;
use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::main::exact::exact_whole::exact_whole;
use sqlbabel_tree::operations::main::exact::holds_whole::holds_whole;
use sqlbabel_tree::operations::main::sql::operator_sql::operator_sql;
use sqlbabel_tree::operations::main::sql::step_sql::step_sql;
use sqlbabel_tree::operations::models::{DecimalType, NumberType, Operator, Rounding, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::round::rounded;
use crate::recipes::main::column_type::column_type;

/// The most digits a Databricks decimal holds.
const MAX_PRECISION: u8 = 38;
/// The largest whole number type.
const LARGEST: WholeType = WholeType {
    bits: 64,
    signed: true,
};
/// Databricks answers in the wider side's type and fails past it. The left side is widened first when the answer needs more, and the answer is put in the wanted type, which fails when it does not fit. An answer whose own type has no equal here takes a decimal that holds every answer.
pub(crate) fn whole_arithmetic(
    operator: Operator,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let wanted = match column_type(result) {
        Some(kind) => kind,
        None => {
            let digits = |side| {
                Some(DecimalType {
                    precision: digits_of_whole(side)?,
                    scale: 0,
                })
            };
            let every = exact_result(operator, digits(left)?, digits(right)?)?;
            if every.precision > MAX_PRECISION {
                return None;
            }
            NumberType::Decimal(every)
        }
    };
    let plain = vec![
        Piece::Operand(0),
        Piece::Sql(operator_sql(operator)),
        Piece::Operand(1),
    ];
    let (NumberType::Whole(left_type), NumberType::Whole(right_type)) =
        (column_type(left)?, column_type(right)?)
    else {
        return cast(plain, wanted);
    };
    let own = if holds_whole(left_type, right_type) {
        left_type
    } else {
        right_type
    };
    if NumberType::Whole(own) == wanted {
        return Some(plain);
    }
    let exact = exact_whole(operator, left, right)?;
    if holds_whole(own, exact) {
        return cast(plain, wanted);
    }
    let wide = if holds_whole(LARGEST, exact) {
        NumberType::Whole(LARGEST)
    } else {
        NumberType::Decimal(DecimalType {
            precision: digits_of_whole(left)?,
            scale: 0,
        })
    };
    let mut widened = cast(vec![Piece::Operand(0)], wide)?;
    widened.extend([Piece::Sql(operator_sql(operator)), Piece::Operand(1)]);
    if wide == wanted {
        return Some(widened);
    }
    cast(widened, wanted)
}

/// The other sign, in the wanted type. Databricks keeps the type and fails past it. An unsigned number's column holds its other sign too, so only the answer is cast: the largest ones fit the wanted type only once they are below zero.
pub(crate) fn whole_negate(value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    let wanted = column_type(result)?;
    if column_type(value)? != wanted && value.signed {
        let mut pieces = vec![Piece::Sql("-")];
        pieces.extend(cast(vec![Piece::Operand(0)], wanted)?);
        return Some(pieces);
    }
    let plain = vec![Piece::Sql("-"), Piece::Operand(0)];
    if column_type(value)? == wanted {
        return Some(plain);
    }
    cast(plain, wanted)
}

/// The size without its sign, in the wanted type. Databricks keeps the type and fails past it, so a value whose answer takes a wider type is widened first.
pub(crate) fn whole_absolute(value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    let wanted = column_type(result)?;
    let mut pieces = vec![Piece::Sql("ABS(")];
    if column_type(value)? == wanted {
        pieces.push(Piece::Operand(0));
    } else {
        pieces.extend(cast(vec![Piece::Operand(0)], wanted)?);
    }
    pieces.push(Piece::Sql(")"));
    Some(pieces)
}

/// Rounding to tens and up. `ROUND` and `BROUND` keep a whole number's type and fail past it, so a value that becomes a wider type is widened first. `FLOOR` and `CEIL` give a decimal. Cutting off is a whole divide. An answer whose own type has no equal here takes a decimal, and never has more digits than the value's type.
pub(crate) fn whole_round(
    value: WholeType,
    digits: i8,
    rounding: Rounding,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let own = column_type(value)?;
    let wanted = match column_type(result) {
        Some(kind) => kind,
        None => NumberType::Decimal(DecimalType {
            precision: digits_of_whole(value)?,
            scale: 0,
        }),
    };
    let widens = matches!(
        (own, wanted),
        (NumberType::Whole(own), NumberType::Whole(wanted)) if own != wanted && holds_whole(wanted, own)
    );
    let (operand, kind) = if widens {
        (cast(vec![Piece::Operand(0)], wanted)?, wanted)
    } else {
        (vec![Piece::Operand(0)], own)
    };
    let is_whole = matches!(kind, NumberType::Whole(_));
    let (answer, answers_in) = if digits >= 0 {
        (operand, Some(kind))
    } else if rounding == Rounding::TowardZero && is_whole {
        let mut pieces = operand;
        pieces.push(Piece::Sql(" DIV "));
        pieces.extend(step_sql(1, digits)?);
        pieces.push(Piece::Sql(" * "));
        pieces.extend(step_sql(1, digits)?);
        (pieces, Some(NumberType::Whole(LARGEST)))
    } else {
        let keeps = matches!(rounding, Rounding::HalfAwayFromZero | Rounding::HalfToEven);
        (
            rounded(operand, digits, rounding),
            (keeps && is_whole).then_some(kind),
        )
    };
    if answers_in == Some(wanted) {
        return Some(answer);
    }
    cast(answer, wanted)
}

/// An exact number as a decimal that holds it. No decimal here has more than 38 digits, so a longer type is refused.
pub(crate) fn to_decimal(value: NumberType, result: DecimalType) -> Option<Vec<Piece>> {
    if result.precision > MAX_PRECISION {
        return None;
    }
    match value {
        NumberType::Whole(whole) => whole_to_decimal(whole, result),
        NumberType::Decimal(own) if own == result => Some(vec![Piece::Operand(0)]),
        NumberType::Decimal(_) => cast(vec![Piece::Operand(0)], NumberType::Decimal(result)),
    }
}

/// A whole number as an exact decimal.
pub(crate) fn whole_to_decimal(value: WholeType, result: DecimalType) -> Option<Vec<Piece>> {
    column_type(value)?;
    cast(vec![Piece::Operand(0)], NumberType::Decimal(result))
}

pub(crate) fn cast(value: Vec<Piece>, kind: NumberType) -> Option<Vec<Piece>> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    match kind {
        NumberType::Whole(WholeType {
            bits: 8,
            signed: true,
        }) => pieces.push(Piece::Sql(" AS TINYINT)")),
        NumberType::Whole(WholeType {
            bits: 16,
            signed: true,
        }) => pieces.push(Piece::Sql(" AS SMALLINT)")),
        NumberType::Whole(WholeType {
            bits: 32,
            signed: true,
        }) => pieces.push(Piece::Sql(" AS INT)")),
        NumberType::Whole(WholeType {
            bits: 64,
            signed: true,
        }) => pieces.push(Piece::Sql(" AS BIGINT)")),
        NumberType::Decimal(kind) => pieces.extend([
            Piece::Sql(" AS DECIMAL("),
            Piece::Number(kind.precision.into()),
            Piece::Sql(","),
            Piece::Number(kind.scale.into()),
            Piece::Sql("))"),
        ]),
        NumberType::Whole(_) => return None,
    }
    Some(pieces)
}
