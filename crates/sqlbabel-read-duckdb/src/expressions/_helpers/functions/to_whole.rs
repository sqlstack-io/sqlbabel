//! A cast of an exact number to an unsigned whole-number type, or to one of 128 bits.

use sqlbabel_syntax::{DataType, Expression};
use sqlbabel_tree::operations::main::exact::exact_rounded::exact_rounded;
use sqlbabel_tree::operations::main::exact::passed_ends::passed_ends;
use sqlbabel_tree::operations::models::{
    CastNull, NumberType, Operation, PastRounding, PastType, Rounding, WholeType,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::whole::written_type;
use crate::expressions::models::Kind;

/// What a cast asks for, and of which value.
#[derive(Clone, Copy)]
pub(crate) struct Asked<'a> {
    result: WholeType,
    past: PastType,
    /// What is cast.
    pub(crate) value: &'a Expression,
}

/// What `expression` asks for, if it is such a cast. `TRY_CAST` gives NULL past the type, and a failure inside its value still fails.
pub(crate) fn asked(expression: &Expression) -> Option<Asked<'_>> {
    let (cast, past) = match expression {
        Expression::Cast(cast) => (cast, PastType::Error),
        Expression::TryCast(cast) => (cast, PastType::Null),
        _ => return None,
    };
    if cast.format.is_some() || cast.default.is_some() {
        return None;
    }
    let (bits, signed) = match cast.to {
        DataType::UInt8 { .. } => (8, false),
        DataType::UInt16 { .. } => (16, false),
        DataType::UInt32 { .. } => (32, false),
        DataType::UInt64 { .. } => (64, false),
        DataType::UInt128 { .. } => (128, false),
        DataType::Int128 { .. } => (128, true),
        _ => return None,
    };
    Some(Asked {
        result: WholeType { bits, signed },
        past,
        value: &cast.this,
    })
}

/// A decimal is rounded first, halves away from zero.
pub(crate) fn to_whole(
    asked: Asked<'_>,
    (node, kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let (node, value) = match kind {
        Kind::Whole(whole) => (node, NumberType::Whole(whole)),
        Kind::WholeNumber(number) => (node, NumberType::Whole(written_type(number))),
        Kind::Decimal(decimal) if decimal.scale == 0 => (node, NumberType::Decimal(decimal)),
        Kind::Decimal(decimal) => {
            let result = exact_rounded(decimal, 0, Rounding::HalfAwayFromZero)
                .ok_or(Unread::UnsupportedTypes)?;
            let rounded = Node::Operation {
                operation: Operation::Round {
                    value: decimal,
                    digits: 0,
                    rounding: Rounding::HalfAwayFromZero,
                    result,
                    past: PastRounding::Error,
                },
                operands: vec![node],
            };
            (rounded, NumberType::Decimal(result))
        }
        Kind::Float(_) | Kind::DoubleList | Kind::Other => return Err(Unread::UnsupportedTypes),
    };
    let past = if passed_ends(value, asked.result) == [false, false] {
        PastType::Error
    } else {
        asked.past
    };
    let node = Node::Operation {
        operation: Operation::ToWhole {
            value,
            result: asked.result,
            past,
            null: CastNull::Null,
        },
        operands: vec![node],
    };
    Ok((node, Kind::Whole(asked.result)))
}
