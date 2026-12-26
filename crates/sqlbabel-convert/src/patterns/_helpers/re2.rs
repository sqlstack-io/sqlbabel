//! The parts of a pattern RE2 and the regex crate read apart: nested classes, `\<` and `\>`.

/// Whether a pattern has no `[` inside a bracket expression other than a `[:name:]` class and no `\<` or `\>`, which the regex crate reads as a nested class and as word boundaries, and RE2 as a `[` and as angle brackets.
pub(crate) fn unnested(pattern: &str) -> bool {
    let mut characters = pattern.chars().peekable();
    let mut in_class = false;
    while let Some(character) = characters.next() {
        match character {
            '\\' if matches!(characters.next(), None | Some('<' | '>')) => return false,
            '[' if !in_class => {
                in_class = true;
                characters.next_if_eq(&'^');
                characters.next_if_eq(&']');
            }
            '[' => {
                if characters.next_if_eq(&':').is_none() {
                    return false;
                }
                characters.next_if_eq(&'^');
                if characters.next_if(char::is_ascii_alphabetic).is_none() {
                    return false;
                }
                while characters.next_if(char::is_ascii_alphabetic).is_some() {}
                if characters.next_if_eq(&':').is_none() || characters.next_if_eq(&']').is_none() {
                    return false;
                }
            }
            ']' if in_class => in_class = false,
            _ => {}
        }
    }
    true
}
