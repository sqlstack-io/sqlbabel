//! A whole number as text in another base.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{DigitsBelowZero, Letters, Operation, WholeType};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// Each function and its base.
const FUNCTIONS: [(&str, u8); 2] = [("bin", 2), ("hex", 16)];
/// The largest base whose digits have no letters. The tree always says capital for these.
const MOST_WITHOUT_LETTERS: u8 = 10;
/// The functions that change the letters.
const CASES: [(&str, Letters); 2] = [("upper", Letters::Capital), ("lower", Letters::Small)];
/// The first and the last base `conv` takes.
const BASES: (u8, u8) = (2, 36);
/// The bits it writes, whatever the type.
const BITS: u16 = 64;
/// The number `conv` reads wrong, and the one it takes it for.
const LOWEST: (i128, i128) = (-9_223_372_036_854_775_808, -1);

/// What the SQL asks for, and of which number.
#[derive(Clone, Copy)]
pub(crate) struct Asked<'a> {
    base: u8,
    is_conv: bool,
    is_minus: bool,
    letters: Letters,
    /// The number.
    pub(crate) value: &'a Expression,
}

/// What `expression` asks for, if it is one of these. `conv` is read from base 10 only.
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
    let is_conv = is_plain(call, "conv");
    let (base, is_minus, value) = match call.args.as_slice() {
        [value, from, Expression::Neg(to)] if is_conv && base_of(from) == Some(10) => {
            (base_of(&to.this)?, true, value)
        }
        [value, from, to] if is_conv && base_of(from) == Some(10) => (base_of(to)?, false, value),
        [value] => {
            let (_, base) = FUNCTIONS
                .into_iter()
                .find(|(name, _)| is_plain(call, name))?;
            (base, false, value)
        }
        _ => return None,
    };
    Some(Asked {
        base,
        is_conv,
        is_minus,
        letters: Letters::Capital,
        value,
    })
}

/// They write the number as 64 bits, or with a minus sign for `conv` to a negative base. `conv` to a positive base takes the lowest BIGINT for -1.
pub(crate) fn whole_digits(
    asked: Asked<'_>,
    (value, kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let Kind::Whole(whole) = kind else {
        return Err(Unread::UnsupportedTypes);
    };
    let reads_lowest_wrong = asked.is_conv && !asked.is_minus && whole.bits == BITS;
    let value = if reads_lowest_wrong {
        without_lowest(value, whole)
    } else {
        value
    };
    let operation = Operation::WholeDigits {
        value: whole,
        base: asked.base,
        below_zero: if asked.is_minus {
            DigitsBelowZero::MinusSign
        } else {
            DigitsBelowZero::Bits(BITS)
        },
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

/// `value`, with -1 for the lowest BIGINT.
fn without_lowest(value: Node, whole: WholeType) -> Node {
    let (replaced, with) = LOWEST;
    Node::Operation {
        operation: Operation::WholeReplace {
            value: whole,
            replaced,
            with,
        },
        operands: vec![value],
    }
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
