//! A whole number as text in another base.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{DigitsBelowZero, Letters, Operation};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// Each function and its base.
const FUNCTIONS: [(&str, u8); 4] = [("bin", 2), ("to_binary", 2), ("hex", 16), ("to_hex", 16)];
/// The largest base whose digits have no letters. The tree always says capital for these.
const MOST_WITHOUT_LETTERS: u8 = 10;
/// The functions that change the letters.
const CASES: [(&str, Letters); 2] = [("upper", Letters::Capital), ("lower", Letters::Small)];
/// The first and the last base `to_base` takes.
const BASES: (u8, u8) = (2, 36);
/// The bits it writes of every type but the 128-bit ones.
const BITS: u16 = 64;

/// What the SQL asks for, and of which number.
#[derive(Clone, Copy)]
pub(crate) struct Asked<'a> {
    base: u8,
    is_to_base: bool,
    letters: Letters,
    /// The number.
    pub(crate) value: &'a Expression,
}

/// What `expression` asks for, if it is one of these.
pub(crate) fn asked(expression: &Expression) -> Option<Asked<'_>> {
    let Expression::Function(call) = expression else {
        return None;
    };
    if let Some(letters) = CASES
        .into_iter()
        .find_map(|(name, letters)| is_plain(call, name).then_some(letters))
    {
        let [inner] = call.args.as_slice() else {
            return None;
        };
        return asked(inner).map(|found| Asked { letters, ..found });
    }
    let is_to_base = is_plain(call, "to_base");
    let (base, value) = match call.args.as_slice() {
        [value, base] if is_to_base => (base_of(base)?, value),
        [value] => {
            let (_, base) = FUNCTIONS
                .into_iter()
                .find(|(name, _)| is_plain(call, name))?;
            (base, value)
        }
        _ => return None,
    };
    Some(Asked {
        base,
        is_to_base,
        letters: Letters::Capital,
        value,
    })
}

/// `hex` and `bin` write 64 bits, or 128 of a 128-bit number. `to_base` fails below zero and takes what a BIGINT holds.
pub(crate) fn whole_digits(
    asked: Asked<'_>,
    (value, kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let Kind::Whole(whole) = kind else {
        return Err(Unread::UnsupportedTypes);
    };
    let is_bigint = whole.bits < BITS || (whole.signed && whole.bits == BITS);
    if asked.is_to_base && !is_bigint {
        return Err(Unread::UnsupportedTypes);
    }
    let below_zero = if asked.is_to_base {
        DigitsBelowZero::Error
    } else {
        DigitsBelowZero::Bits(whole.bits.max(BITS))
    };
    let operation = Operation::WholeDigits {
        value: whole,
        base: asked.base,
        below_zero,
        letters: if asked.base > MOST_WITHOUT_LETTERS {
            asked.letters
        } else {
            Letters::Capital
        },
        whole_groups_of: 1,
    };
    let node = Node::Operation {
        operation,
        operands: vec![value],
    };
    Ok((node, Kind::Other))
}

/// A base written as a number.
fn base_of(expression: &Expression) -> Option<u8> {
    match expression {
        Expression::Literal(literal) => match literal.as_ref() {
            Literal::Number(text) => (BASES.0..=BASES.1).find(|base| base.to_string() == *text),
            _ => None,
        },
        _ => None,
    }
}
