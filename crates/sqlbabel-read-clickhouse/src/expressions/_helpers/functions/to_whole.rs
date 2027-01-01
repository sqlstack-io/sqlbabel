//! A cast of an exact number to an unsigned whole-number type, or to one of 128 bits or more.

use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_syntax::expressions::operators::models::Cast;
use sqlbabel_syntax::{DataType, Expression};
use sqlbabel_tree::operations::main::exact::exact_rounded::exact_rounded;
use sqlbabel_tree::operations::main::exact::passed_ends::passed_ends;
use sqlbabel_tree::operations::models::{
    CastNull, NumberType, Operation, PastRounding, PastType, Rounding, WholeType,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// Each type's own name and its type. ClickHouse tells upper case from lower in these.
const TYPES: [(&str, u16, bool); 8] = [
    ("UInt8", 8, false),
    ("UInt16", 16, false),
    ("UInt32", 32, false),
    ("UInt64", 64, false),
    ("UInt128", 128, false),
    ("UInt256", 256, false),
    ("Int128", 128, true),
    ("Int256", 256, true),
];
/// The names other databases use, which are unsigned with a word after them, in any case.
const ALIASES: [(&str, u16); 5] = [
    ("TINYINT", 8),
    ("SMALLINT", 16),
    ("INT", 32),
    ("INTEGER", 32),
    ("BIGINT", 64),
];

/// What a cast asks for, and of which value.
#[derive(Clone, Copy)]
pub(crate) struct Asked<'a> {
    result: WholeType,
    /// What a whole number outside the type does.
    past: PastType,
    null: CastNull,
    /// Whether it fails for a decimal when the number ClickHouse keeps under a NULL is past the type. Only `accurateCast` looks at the NULL first.
    sees_hidden: bool,
    /// What is cast.
    pub(crate) value: &'a Expression,
}

/// What `expression` asks for, if it is such a cast. With ClickHouse's default settings, a cast to a type that is not `Nullable` fails on NULL.
pub(crate) fn asked(expression: &Expression) -> Option<Asked<'_>> {
    if let Expression::Cast(cast) = expression {
        let (result, null) = written_type(cast)?;
        return Some(Asked {
            result,
            past: PastType::Wraps,
            null,
            sees_hidden: true,
            value: &cast.this,
        });
    }
    let Expression::Function(call) = expression else {
        return None;
    };
    if let [value] = call.args.as_slice() {
        let (_, bits, signed) = TYPES.into_iter().find(|(name, _, _)| {
            call.name
                .strip_prefix("to")
                .is_some_and(|written| written == *name)
                && is_plain(call, &call.name)
        })?;
        return Some(Asked {
            result: WholeType { bits, signed },
            past: PastType::Wraps,
            null: CastNull::Null,
            sees_hidden: true,
            value,
        });
    }
    let [value, Expression::Literal(kind)] = call.args.as_slice() else {
        return None;
    };
    let Literal::String(kind) = kind.as_ref() else {
        return None;
    };
    let (result, null) = named_type(kind)?;
    let (past, null, sees_hidden) = if is_plain(call, "accurateCast") {
        (PastType::Error, null, false)
    } else if is_plain(call, "accurateCastOrNull") {
        (PastType::Null, CastNull::Null, true)
    } else {
        return None;
    };
    Some(Asked {
        result,
        past,
        null,
        sees_hidden,
        value,
    })
}

/// Every cast cuts a decimal's digits off, and then fails past the type, `accurateCastOrNull` too. Only a whole number wraps round or becomes NULL.
pub(crate) fn to_whole(
    asked: Asked<'_>,
    (node, kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let may_be_null = !matches!(node, Node::Value(_));
    let (node, value) = match kind {
        Kind::Whole(whole) | Kind::WholeNumber(_, whole) => (node, NumberType::Whole(whole)),
        Kind::Decimal(decimal) if decimal.scale == 0 => (node, NumberType::Decimal(decimal)),
        Kind::Decimal(decimal) => {
            let result =
                exact_rounded(decimal, 0, Rounding::TowardZero).ok_or(Unread::UnsupportedTypes)?;
            let cut = Node::Operation {
                operation: Operation::Round {
                    value: decimal,
                    digits: 0,
                    rounding: Rounding::TowardZero,
                    result,
                    past: PastRounding::Error,
                },
                operands: vec![node],
            };
            (cut, NumberType::Decimal(result))
        }
        Kind::Float(_) | Kind::DoubleList | Kind::Other => return Err(Unread::UnsupportedTypes),
    };
    let always_fits = passed_ends(value, asked.result) == [false, false];
    let past = if always_fits || matches!(value, NumberType::Decimal(_)) {
        PastType::Error
    } else {
        asked.past
    };
    let hides_a_number =
        asked.sees_hidden && may_be_null && !always_fits && matches!(value, NumberType::Decimal(_));
    let null = if hides_a_number && asked.null == CastNull::Null {
        CastNull::NullOrError
    } else {
        asked.null
    };
    let node = Node::Operation {
        operation: Operation::ToWhole {
            value,
            result: asked.result,
            past,
            null,
        },
        operands: vec![node],
    };
    Ok((node, Kind::Whole(asked.result)))
}

fn written_type(cast: &Cast) -> Option<(WholeType, CastNull)> {
    if cast.format.is_some() || cast.default.is_some() {
        return None;
    }
    match &cast.to {
        DataType::Nullable { inner } => Some((plain_type(inner)?, CastNull::Null)),
        DataType::Custom { name } => named_type(name),
        other => Some((plain_type(other)?, CastNull::Error)),
    }
}

fn plain_type(kind: &DataType) -> Option<WholeType> {
    let DataType::ClickHouse { clickhouse_type } = kind else {
        return None;
    };
    if clickhouse_type.arguments.is_some() || clickhouse_type.display_width.is_some() {
        return None;
    }
    match clickhouse_type.words.as_slice() {
        [] => own_name(&clickhouse_type.name),
        [word] if word.eq_ignore_ascii_case("UNSIGNED") => ALIASES
            .into_iter()
            .find(|(name, _)| clickhouse_type.name.eq_ignore_ascii_case(name))
            .map(|(_, bits)| WholeType {
                bits,
                signed: false,
            }),
        _ => None,
    }
}

/// A type written as text: its own name, alone or in `Nullable`.
fn named_type(text: &str) -> Option<(WholeType, CastNull)> {
    let inner = text
        .strip_prefix("Nullable(")
        .and_then(|rest| rest.strip_suffix(')'));
    match inner {
        Some(name) => Some((own_name(name)?, CastNull::Null)),
        None => Some((own_name(text)?, CastNull::Error)),
    }
}

fn own_name(text: &str) -> Option<WholeType> {
    TYPES
        .into_iter()
        .find(|(name, _, _)| *name == text)
        .map(|(_, bits, signed)| WholeType { bits, signed })
}
