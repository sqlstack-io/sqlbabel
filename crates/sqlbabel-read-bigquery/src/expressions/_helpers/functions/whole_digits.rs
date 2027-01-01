//! A whole number as text in another base.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{DigitsBelowZero, Letters, Operation};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::functions::round::is_plain;
use crate::expressions::models::Kind;

/// Each format, its base and its letters.
const FORMATS: [(&str, u8, Letters); 3] = [
    ("%x", 16, Letters::Small),
    ("%X", 16, Letters::Capital),
    ("%o", 8, Letters::Capital),
];
/// The largest base whose digits have no letters. The tree always says capital for these.
const MOST_WITHOUT_LETTERS: u8 = 10;
/// The functions that change the letters.
const CASES: [(&str, Letters); 2] = [("UPPER", Letters::Capital), ("LOWER", Letters::Small)];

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
    let (true, [Expression::Literal(format), value]) =
        (is_plain(call, "FORMAT"), call.args.as_slice())
    else {
        return None;
    };
    let Literal::String(format) = format.as_ref() else {
        return None;
    };
    FORMATS
        .into_iter()
        .find(|(name, _, _)| name == format)
        .map(|(_, base, letters)| Asked {
            base,
            letters,
            value,
        })
}

/// `FORMAT` puts a minus sign in front of a number below zero.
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
        below_zero: DigitsBelowZero::MinusSign,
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
