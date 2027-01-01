//! `whole`: PostgreSQL's SQL for whole numbers.

use sqlbabel_tree::operations::main::exact::digits_of_whole::digits_of_whole;
use sqlbabel_tree::operations::main::exact::exact_whole::exact_whole;
use sqlbabel_tree::operations::main::exact::holds_whole::holds_whole;
use sqlbabel_tree::operations::main::sql::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{DecimalType, NumberType, Operator, Rounding, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::round::rounded;
use crate::recipes::main::column_type::column_type;

/// The largest whole number type.
const LARGEST: WholeType = WholeType {
    bits: 64,
    signed: true,
};
/// PostgreSQL answers in the wider side's type and fails past it. The left side is widened first when the answer needs more, and the answer is put in the wanted type, which fails when it does not fit.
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

/// The other sign, in the wanted type. PostgreSQL keeps the type and fails past it. An unsigned number's column holds its other sign too, so only the answer is cast: the largest ones fit the wanted type only once they are below zero.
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

/// The size without its sign, in the wanted type. PostgreSQL keeps the type and fails past it, so a value whose answer takes a wider type is widened first.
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

/// Rounding to tens and up. PostgreSQL answers in numeric, which is put in the wanted type and fails past it.
pub(crate) fn whole_round(
    value: WholeType,
    digits: i8,
    rounding: Rounding,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let wanted = column_type(result)?;
    let operand = vec![Piece::Operand(0)];
    if digits < 0 {
        return cast(rounded(operand, digits, rounding)?, wanted);
    }
    if column_type(value)? == wanted {
        return Some(operand);
    }
    cast(operand, wanted)
}

/// A whole number as an exact decimal.
/// An exact number as a decimal that holds it.
pub(crate) fn to_decimal(value: NumberType, result: DecimalType) -> Option<Vec<Piece>> {
    if let NumberType::Whole(whole) = value {
        column_type(whole)?;
    }
    cast(vec![Piece::Operand(0)], NumberType::Decimal(result))
}

pub(crate) fn whole_to_decimal(value: WholeType, result: DecimalType) -> Option<Vec<Piece>> {
    column_type(value)?;
    cast(vec![Piece::Operand(0)], NumberType::Decimal(result))
}

pub(crate) fn cast(value: Vec<Piece>, kind: NumberType) -> Option<Vec<Piece>> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    match kind {
        NumberType::Whole(WholeType {
            bits: 16,
            signed: true,
        }) => pieces.push(Piece::Sql(" AS SMALLINT)")),
        NumberType::Whole(WholeType {
            bits: 32,
            signed: true,
        }) => pieces.push(Piece::Sql(" AS INTEGER)")),
        NumberType::Whole(WholeType {
            bits: 64,
            signed: true,
        }) => pieces.push(Piece::Sql(" AS BIGINT)")),
        NumberType::Decimal(kind) => pieces.extend([
            Piece::Sql(" AS NUMERIC("),
            Piece::Number(kind.precision.into()),
            Piece::Sql(","),
            Piece::Number(kind.scale.into()),
            Piece::Sql("))"),
        ]),
        NumberType::Whole(_) => return None,
    }
    Some(pieces)
}
