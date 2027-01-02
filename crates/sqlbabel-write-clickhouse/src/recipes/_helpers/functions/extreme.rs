//! `extreme`: ClickHouse's SQL for the greatest or the least of two values.

use sqlbabel_tree::operations::main::sql::extreme_sql::extreme_sql;
use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{
    ExtremeFunctions, ExtremeOf, FloatWidth, NanBeside, Nulls, NumberType, Operation, Pick,
    WholeType,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::{accurate_cast, whole_to_decimal};
use crate::recipes::main::column_type::column_type;

/// The most digits a ClickHouse decimal holds.
const MAX_PRECISION: u8 = 76;
/// The most bits of a whole number that ClickHouse casts to a decimal with decimals.
const LARGEST_CAST: u16 = 64;

/// `greatest` and `least` skip NULL and NaN. Its `nan` has 64 bits. `max2` and `min2` give NULL beside a NULL and otherwise the second side beside a NaN, always in 64 bits.
pub(crate) fn extreme(operation: Operation) -> Option<Vec<Piece>> {
    let Operation::Extreme { pick, nulls, value } = operation else {
        return None;
    };
    if let ExtremeOf::Float {
        width,
        nan: NanBeside::First,
    } = value
    {
        let pieces = filled(match pick {
            Pick::Greatest => "max2(@, #)",
            Pick::Least => "min2(@, #)",
        });
        return (nulls == Nulls::NullIfAny && width == FloatWidth::Double).then_some(pieces);
    }
    if let ExtremeOf::Float { width, nan } = value {
        let mut pieces = float_extreme(pick, nulls, nan);
        if width == FloatWidth::Single && nan == NanBeside::Wins {
            pieces.insert(0, Piece::Sql("toFloat32("));
            pieces.push(Piece::Sql(")"));
        }
        return Some(pieces);
    }
    extreme_sql(
        operation,
        ExtremeFunctions {
            greatest: "greatest(",
            least: "least(",
            close: ")",
            nulls: Nulls::Skipped,
            stored: |kind| match kind {
                NumberType::Whole(whole) => column_type(whole),
                NumberType::Decimal(decimal) => {
                    (decimal.precision <= MAX_PRECISION).then_some(kind)
                }
            },
            by_itself: |left, right, wanted| {
                storage(left.precision.max(right.precision)) >= wanted.precision
            },
            cast: in_type,
        },
    )
}

fn float_extreme(pick: Pick, nulls: Nulls, nan: NanBeside) -> Vec<Piece> {
    let (first, second) = (Piece::Operand(0), Piece::Operand(1));
    let mut pieces: Vec<Piece> = Vec::new();
    if nulls != Nulls::Skipped {
        pieces.push(Piece::Sql("if("));
    }
    if matches!(nulls, Nulls::NullIfAny | Nulls::NullIfFirst) {
        pieces.push(first);
    }
    if nulls == Nulls::NullIfAny {
        pieces.push(Piece::Sql(" IS NULL OR "));
    }
    if matches!(nulls, Nulls::NullIfAny | Nulls::NullIfSecond) {
        pieces.push(second);
    }
    if nulls != Nulls::Skipped {
        pieces.push(Piece::Sql(" IS NULL, NULL, "));
    }
    if nan == NanBeside::Wins {
        pieces.extend([
            Piece::Sql("if(isNaN("),
            first,
            Piece::Sql(") OR isNaN("),
            second,
            Piece::Sql("), nan, "),
        ]);
    }
    let own = match pick {
        Pick::Greatest => "greatest(",
        Pick::Least => "least(",
    };
    pieces.extend([
        Piece::Sql(own),
        first,
        Piece::Sql(", "),
        second,
        Piece::Sql(")"),
    ]);
    if nulls != Nulls::Skipped {
        pieces.push(Piece::Sql(")"));
    }
    if nan == NanBeside::Wins {
        pieces.push(Piece::Sql(")"));
    }
    pieces
}

/// A side in the answer's type, which fails when that does not hold it.
fn in_type(side: Vec<Piece>, own: NumberType, wanted: NumberType) -> Option<Vec<Piece>> {
    let pieces = match (own, wanted) {
        (_, NumberType::Whole(kind)) => return accurate_cast(side, kind),
        (NumberType::Whole(own), NumberType::Decimal(decimal)) => {
            if own.bits > LARGEST_CAST && decimal.scale > 0 {
                return None;
            }
            whole_to_decimal(own, decimal)
        }
        (NumberType::Decimal(_), NumberType::Decimal(decimal)) => whole_to_decimal(
            WholeType {
                bits: LARGEST_CAST,
                signed: true,
            },
            decimal,
        ),
    };
    Some(
        pieces
            .into_iter()
            .flat_map(|piece| match piece {
                Piece::Operand(_) => side.clone(),
                other => vec![other],
            })
            .collect(),
    )
}

/// The digits of the storage ClickHouse keeps a decimal of `digits` digits in.
fn storage(digits: u8) -> u8 {
    [9, 18, 38]
        .into_iter()
        .find(|stored| digits <= *stored)
        .unwrap_or(MAX_PRECISION)
}
