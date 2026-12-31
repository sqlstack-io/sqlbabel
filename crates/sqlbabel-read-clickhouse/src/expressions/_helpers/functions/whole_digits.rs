//! A whole number as text in another base.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{DigitsBelowZero, Letters, Operation};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// Each function, its base and how many digits a byte has.
const FUNCTIONS: [(&str, u8, u8); 2] = [("bin", 2, 8), ("hex", 16, 2)];
/// The largest base whose digits have no letters. The tree always says capital for these.
const MOST_WITHOUT_LETTERS: u8 = 10;
/// The functions that change the letters.
const CASES: [(&str, Letters); 2] = [("upper", Letters::Capital), ("lower", Letters::Small)];

/// What the SQL asks for, and of which number.
#[derive(Clone, Copy)]
pub(crate) struct Asked<'a> {
    base: u8,
    whole_groups_of: u8,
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
    let (_, base, whole_groups_of) = FUNCTIONS
        .into_iter()
        .find(|(name, _, _)| is_plain(call, name))?;
    match call.args.as_slice() {
        [value] => Some(Asked {
            base,
            whole_groups_of,
            letters: Letters::Capital,
            value,
        }),
        _ => None,
    }
}

/// They write every byte of the number's own type from the first that is not zero.
pub(crate) fn whole_digits(
    asked: Asked<'_>,
    (value, kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let Kind::Whole(whole) = kind else {
        return Err(Unread::UnsupportedTypes);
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
        whole_groups_of: asked.whole_groups_of,
    };
    let node = Node::Operation {
        operation,
        operands: vec![value],
    };
    Ok((node, Kind::Other))
}
