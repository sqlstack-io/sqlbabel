//! A class named inside a bracket expression, such as `[:alpha:]`.

use std::iter::Peekable;
use std::str::Chars;

/// Skips a class named inside a bracket expression, such as `[:alpha:]` once its `[` is read, so its `]` does not close the bracket; false where no letters and `:]` follow.
pub(crate) fn named_class(characters: &mut Peekable<Chars<'_>>) -> bool {
    characters.next();
    characters.next_if_eq(&'^');
    let mut letters = 0;
    while characters.next_if(char::is_ascii_alphabetic).is_some() {
        letters += 1;
    }
    letters > 0 && characters.next_if_eq(&':').is_some() && characters.next_if_eq(&']').is_some()
}
