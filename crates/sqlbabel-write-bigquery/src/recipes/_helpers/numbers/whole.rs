//! `whole`: BigQuery's SQL for whole numbers.

use sqlbabel_tree::operations::main::exact::digits_of_whole::digits_of_whole;
use sqlbabel_tree::operations::main::exact::exact_whole::exact_whole;
use sqlbabel_tree::operations::main::exact::holds_whole::holds_whole;
use sqlbabel_tree::operations::main::sql::operator_sql::operator_sql;
use sqlbabel_tree::operations::main::sql::step_sql::step_sql;
use sqlbabel_tree::operations::models::{DecimalType, NumberType, Operator, Rounding, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::round::rounded;
use crate::recipes::_helpers::operators::exact_divide::{fits_bignumeric, fits_numeric};
use crate::recipes::main::column_type::column_type;

/// The decimals a BIGNUMERIC holds.
const BIGNUMERIC_SCALE: u8 = 38;
/// The largest whole number type.
const LARGEST: WholeType = WholeType {
    bits: 64,
    signed: true,
};
/// BigQuery answers in the wider side's type and fails past it. The left side is widened first when the answer needs more, and the answer is put in the wanted type, which fails when it does not fit.
pub(crate) fn whole_arithmetic(
    operator: Operator,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let wanted = column_type(result)?;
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
            precision: 38,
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

/// The other sign, in the wanted type. BigQuery keeps the type and fails past it. An unsigned number's column holds its other sign too, so only the answer is cast: the largest ones fit the wanted type only once they are below zero.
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

/// The size without its sign, in the wanted type. BigQuery keeps the type and fails past it, so a value whose answer takes a wider type is widened first.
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

/// Rounding to tens and up. BigQuery's own functions turn a whole number into floating point, so it is made an exact decimal first. Cutting off is a whole divide.
pub(crate) fn whole_round(
    value: WholeType,
    digits: i8,
    rounding: Rounding,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let (own, wanted) = (column_type(value)?, column_type(result)?);
    let operand = vec![Piece::Operand(0)];
    if digits >= 0 {
        return if own == wanted {
            Some(operand)
        } else {
            cast(operand, wanted)
        };
    }
    if own == NumberType::Whole(LARGEST) && rounding == Rounding::TowardZero {
        let mut pieces = vec![Piece::Sql("DIV("), Piece::Operand(0), Piece::Sql(", ")];
        pieces.extend(step_sql(1, digits)?);
        pieces.push(Piece::Sql(") * "));
        pieces.extend(step_sql(1, digits)?);
        return if own == wanted {
            Some(pieces)
        } else {
            cast(pieces, wanted)
        };
    }
    let exact = DecimalType {
        precision: digits_of_whole(value)?,
        scale: 0,
    };
    let operand = match own {
        NumberType::Whole(_) => cast(operand, NumberType::Decimal(exact))?,
        NumberType::Decimal(_) => operand,
    };
    cast(rounded(operand, exact, digits, rounding)?, wanted)
}

/// An exact number as a decimal that holds it. A BIGNUMERIC holds every number of up to 38 digits before the point and 38 after it, and every one of 128 bits.
pub(crate) fn to_decimal(value: NumberType, result: DecimalType) -> Option<Vec<Piece>> {
    let stored = match value {
        NumberType::Whole(whole) => column_type(whole)?,
        NumberType::Decimal(_) => value,
    };
    let is_stored = stored == NumberType::Decimal(result) && matches!(value, NumberType::Whole(_));
    if !is_stored && (!fits_bignumeric(result) || result.scale > BIGNUMERIC_SCALE) {
        return None;
    }
    cast(vec![Piece::Operand(0)], NumberType::Decimal(result))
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
            bits: 64,
            signed: true,
        }) => pieces.push(Piece::Sql(" AS INT64)")),
        NumberType::Decimal(kind) if fits_numeric(kind) => pieces.push(Piece::Sql(" AS NUMERIC)")),
        NumberType::Decimal(_) => pieces.push(Piece::Sql(" AS BIGNUMERIC)")),
        NumberType::Whole(_) => return None,
    }
    Some(pieces)
}
