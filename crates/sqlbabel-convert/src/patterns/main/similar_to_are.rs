//! A SIMILAR TO pattern as the advanced regular expression PostgreSQL matches it with.

use std::str::Chars;

use crate::patterns::constants::{ESCAPE_LENGTH, ESCAPE_QUOTES, INSIDE_CLASS};
use crate::patterns::models::Unread;

/// A SIMILAR TO pattern as the advanced regular expression PostgreSQL 17's `similar_escape` writes for it, escaped by `escape`: a backslash when `None`, none when empty; `%` as `.*`, `_` as `.`, `(` as a non-capturing group, `.`, `^`, `$` and an unescaped backslash escaped, an escaped character kept escaped, and escape-double-quotes as the separators SUBSTRING reads, all between `^(?:` and `)$`. An escape of more than one character, or a third escape-double-quote, is `Unread::Escape` with PostgreSQL's SQLSTATE and message.
pub fn similar_to_are(pattern: &str, escape: Option<&str>) -> Result<String, Unread> {
    let escape: Option<char> = match escape {
        None => Some('\\'),
        Some(escape) => {
            let mut characters: Chars<'_> = escape.chars();
            match (characters.next(), characters.next()) {
                (None, _) => None,
                (Some(escape), None) => Some(escape),
                (Some(_), Some(_)) => return Err(Unread::Escape(ESCAPE_LENGTH.0, ESCAPE_LENGTH.1)),
            }
        }
    };
    let mut written: String = String::from("^(?:");
    let mut escaped: bool = false;
    let mut quotes: usize = 0;
    let mut depth: usize = 0;
    let mut position: usize = 0;
    for character in pattern.chars() {
        if escaped {
            if character == '"' && depth == 0 {
                written.push_str(match quotes {
                    0 => "){1,1}?(",
                    1 => "){1,1}(?:",
                    _ => return Err(Unread::Escape(ESCAPE_QUOTES.0, ESCAPE_QUOTES.1)),
                });
                quotes += 1;
            } else {
                written.push('\\');
                written.push(character);
                position = INSIDE_CLASS;
            }
            escaped = false;
        } else if Some(character) == escape {
            escaped = true;
        } else if depth > 0 {
            if character == '\\' {
                written.push('\\');
            }
            written.push(character);
            match character {
                ']' if position >= INSIDE_CLASS => depth -= 1,
                '[' => {
                    depth += 1;
                    position = INSIDE_CLASS;
                }
                '^' => position += 1,
                _ => position = INSIDE_CLASS,
            }
        } else {
            match character {
                '[' => {
                    written.push('[');
                    depth = 1;
                    position = 1;
                }
                '%' => written.push_str(".*"),
                '_' => written.push('.'),
                '(' => written.push_str("(?:"),
                '\\' | '.' | '^' | '$' => {
                    written.push('\\');
                    written.push(character);
                }
                other => written.push(other),
            }
        }
    }
    written.push_str(")$");
    Ok(written)
}
