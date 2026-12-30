//! `whole`: Databricks's SQL for whole numbers.

use sqlbabel_tree::operations::main::digits_of_whole::digits_of_whole;
use sqlbabel_tree::operations::main::exact_result::exact_result;
use sqlbabel_tree::operations::main::exact_whole::exact_whole;
use sqlbabel_tree::operations::main::holds_whole::holds_whole;
use sqlbabel_tree::operations::main::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{DecimalType, Operator, WholeType};
use sqlbabel_tree::tree::models::ColumnType;
use sqlbabel_tree::writing::models::Piece;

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
            ColumnType::Decimal(every)
        }
    };
    let plain = vec![
        Piece::Operand(0),
        Piece::Sql(operator_sql(operator)),
        Piece::Operand(1),
    ];
    let (ColumnType::Whole(left_type), ColumnType::Whole(right_type)) =
        (column_type(left)?, column_type(right)?)
    else {
        return cast(plain, wanted);
    };
    let own = if holds_whole(left_type, right_type) {
        left_type
    } else {
        right_type
    };
    if ColumnType::Whole(own) == wanted {
        return Some(plain);
    }
    let exact = exact_whole(operator, left, right)?;
    if holds_whole(own, exact) {
        return cast(plain, wanted);
    }
    let wide = if holds_whole(LARGEST, exact) {
        ColumnType::Whole(LARGEST)
    } else {
        ColumnType::Decimal(DecimalType {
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

/// A whole number as an exact decimal.
pub(crate) fn whole_to_decimal(value: WholeType, result: DecimalType) -> Option<Vec<Piece>> {
    column_type(value)?;
    cast(vec![Piece::Operand(0)], ColumnType::Decimal(result))
}

fn cast(value: Vec<Piece>, kind: ColumnType) -> Option<Vec<Piece>> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    match kind {
        ColumnType::Whole(WholeType {
            bits: 8,
            signed: true,
        }) => pieces.push(Piece::Sql(" AS TINYINT)")),
        ColumnType::Whole(WholeType {
            bits: 16,
            signed: true,
        }) => pieces.push(Piece::Sql(" AS SMALLINT)")),
        ColumnType::Whole(WholeType {
            bits: 32,
            signed: true,
        }) => pieces.push(Piece::Sql(" AS INT)")),
        ColumnType::Whole(WholeType {
            bits: 64,
            signed: true,
        }) => pieces.push(Piece::Sql(" AS BIGINT)")),
        ColumnType::Decimal(kind) => pieces.extend([
            Piece::Sql(" AS DECIMAL("),
            Piece::Number(kind.precision.into()),
            Piece::Sql(","),
            Piece::Number(kind.scale.into()),
            Piece::Sql("))"),
        ]),
        ColumnType::Whole(_) | ColumnType::Other => return None,
    }
    Some(pieces)
}
