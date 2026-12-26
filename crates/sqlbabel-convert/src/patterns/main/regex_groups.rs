//! The capture groups of a pattern RE2 and the regex crate both read.

use crate::patterns::main::named_class::named_class;

/// The capture groups of a known pattern whose parentheses balance outside classes and escapes; `None` for any other, or one naming its groups.
pub fn regex_groups(pattern: &str) -> Option<usize> {
    let mut groups = 0;
    let mut depth: usize = 0;
    let mut characters = pattern.chars().peekable();
    let mut in_class = false;
    while let Some(character) = characters.next() {
        match character {
            '\\' => {
                characters.next()?;
            }
            '[' if !in_class => {
                in_class = true;
                if characters.peek() == Some(&'^') {
                    characters.next();
                }
                if characters.peek() == Some(&']') {
                    characters.next();
                }
            }
            '[' if in_class && characters.peek() == Some(&':') && !named_class(&mut characters) => {
                return None;
            }
            ']' if in_class => in_class = false,
            '(' if !in_class => {
                depth += 1;
                if characters.peek() == Some(&'?') {
                    characters.next();
                    if matches!(characters.peek(), Some('P' | '<')) {
                        return None;
                    }
                } else {
                    groups += 1;
                }
            }
            ')' if !in_class => depth = depth.checked_sub(1)?,
            _ => {}
        }
    }
    (depth == 0 && !in_class).then_some(groups)
}
