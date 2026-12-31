//! A whole number as text in another base.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{DigitsBelowZero, Letters, Operation};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::functions::round::is_plain;
use crate::expressions::models::Kind;

/// Each function and its base.
const FUNCTIONS: [(&str, u8); 3] = [("to_bin", 2), ("to_oct", 8), ("to_hex", 16)];
/// The largest base whose digits have no letters. The tree always says capital for these.
const MOST_WITHOUT_LETTERS: u8 = 10;
/// The functions that change the letters.
const CASES: [(&str, Letters); 2] = [("upper", Letters::Capital), ("lower", Letters::Small)];
/// The smallest type they take.
const FEWEST_BITS: u16 = 32;

/// What the SQL asks for, and of which number.
#[derive(Clone, Copy)]
pub(crate) struct Asked<'a> {
    base: u8,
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
    let (_, base) = FUNCTIONS
        .into_iter()
        .find(|(name, _)| is_plain(call, name))?;
    match call.args.as_slice() {
        [value] => Some(Asked {
            base,
            letters: Letters::Small,
            value,
        }),
        _ => None,
    }
}

/// They write the bits of an INTEGER or a BIGINT, so -1 has 32 or 64. A SMALLINT fails.
pub(crate) fn whole_digits(
    asked: Asked<'_>,
    (value, kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let whole = match kind {
        Kind::Whole(whole) if whole.bits >= FEWEST_BITS => whole,
        _ => return Err(Unread::UnsupportedTypes),
    };
    let operation = Operation::WholeDigits {
        value: whole,
        base: asked.base,
        below_zero: DigitsBelowZero::Bits(whole.bits),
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
