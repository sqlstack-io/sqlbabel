//! Bracket expressions, escapes and literal characters of a PostgreSQL advanced regular expression, written for the regex crate and RE2.

use crate::patterns::_helpers::are::Reader;
use crate::patterns::constants::{
    CHARACTER_CLASS, CHARACTER_RANGE, CONTROL_ENTRY_BITS, CONTROL_RANGES, INVALID_ESCAPE,
    POSIX_CLASSES, REGEX_META_CHARACTERS, UNBALANCED_BRACKETS,
};
use crate::patterns::models::Unread;

/// One member of a bracket expression.
#[derive(Clone, Copy)]
enum Member {
    Character(char),
    Range(char, char),
    Class(&'static str),
}

impl Reader {
    /// A bracket expression once its `[` is read, as a class of the regex crate and RE2: each ASCII letter with its other case and `[:upper:]` and `[:lower:]` as `[:alpha:]` when the expression folds ASCII letters, as PostgreSQL folds them in its C locale.
    pub(crate) fn bracket(&mut self) -> Result<String, Unread> {
        let negated: bool = self.peek() == Some('^');
        if negated {
            self.next();
        }
        let mut members: Vec<Member> = Vec::new();
        loop {
            let character: char = self.next().ok_or(Unread::Invalid(UNBALANCED_BRACKETS))?;
            let first: bool = members.is_empty();
            if character == ']' && !first {
                break;
            }
            if character == '-' && !first && self.peek() != Some(']') {
                return Err(Unread::Invalid(CHARACTER_RANGE));
            }
            let member: Member = match character {
                '[' => self.opening_member()?,
                '\\' => {
                    let escaped: char = self.next().ok_or(Unread::Invalid(INVALID_ESCAPE))?;
                    match class_escape(escaped) {
                        Some(class) if escaped.is_ascii_lowercase() => Member::Class(class),
                        Some(_) => {
                            return Err(Unread::Unsupported(
                                "a negated class escape inside a bracket expression",
                            ));
                        }
                        None => Member::Character(self.escaped_character(escaped)?),
                    }
                }
                other => Member::Character(other),
            };
            let ranged: bool =
                self.peek() == Some('-') && self.peek_at(1).is_some_and(|c| c != ']');
            match member {
                Member::Character(low) if ranged => {
                    self.next();
                    let high: char = self.range_end()?;
                    if high < low {
                        return Err(Unread::Invalid(CHARACTER_RANGE));
                    }
                    members.push(Member::Range(low, high));
                }
                Member::Class(_) if ranged => return Err(Unread::Invalid(CHARACTER_RANGE)),
                member => members.push(member),
            }
        }
        let mut written: String = String::from(if negated { "[^" } else { "[" });
        for member in members {
            written.push_str(&written_member(member, self.insensitive()));
        }
        written.push(']');
        Ok(written)
    }

    /// A member starting with `[` once it is read: a named class, or `[` itself; a collating element or equivalence class is not read.
    fn opening_member(&mut self) -> Result<Member, Unread> {
        match self.peek() {
            Some(':') => {
                self.next();
                if matches!(self.peek(), Some('<' | '>')) {
                    return Err(Unread::Unsupported("a word-boundary escape"));
                }
                let mut name: String = String::new();
                while let Some(letter) = self.peek().filter(char::is_ascii_alphabetic) {
                    name.push(letter);
                    self.next();
                }
                if self.next() != Some(':') || self.next() != Some(']') {
                    return Err(Unread::Invalid(UNBALANCED_BRACKETS));
                }
                let class: &'static str = POSIX_CLASSES
                    .into_iter()
                    .find(|class| *class == name)
                    .ok_or(Unread::Invalid(CHARACTER_CLASS))?;
                Ok(Member::Class(
                    match self.insensitive() && matches!(class, "upper" | "lower") {
                        true => "alpha",
                        false => class,
                    },
                ))
            }
            Some('.' | '=') => Err(Unread::Unsupported(
                "a collating element or equivalence class",
            )),
            _ => Ok(Member::Character('[')),
        }
    }

    /// The character an escape other than a class escape or an anchor stands for once its `\` and `escaped` are read: a character entry such as `\n` or `\b`, which is a backspace in PostgreSQL, `\B`, a backslash, a control entry `\cX`, the code of whichever character X follows it ANDed with 0o37 as PostgreSQL's lexer reads it, or the escaped character itself when it is not a letter or digit. Backreferences, octal, hexadecimal and Unicode entries and word-boundary escapes are not read; any other letter or digit is refused as PostgreSQL refuses it.
    pub(crate) fn escaped_character(&mut self, escaped: char) -> Result<char, Unread> {
        match escaped {
            'n' => Ok('\n'),
            't' => Ok('\t'),
            'r' => Ok('\r'),
            'f' => Ok('\u{0C}'),
            'v' => Ok('\u{0B}'),
            'a' => Ok('\u{07}'),
            'e' => Ok('\u{1B}'),
            'b' => Ok('\u{08}'),
            'B' => Ok('\\'),
            'c' => self
                .next()
                .and_then(|code| char::from_u32(u32::from(code) & CONTROL_ENTRY_BITS))
                .ok_or(Unread::Invalid(INVALID_ESCAPE)),
            '0'..='9' => Err(Unread::Unsupported("a backreference or octal escape")),
            'm' | 'M' | 'y' | 'Y' => Err(Unread::Unsupported("a word-boundary escape")),
            'x' | 'u' | 'U' => Err(Unread::Unsupported("a character-code escape")),
            letter if letter.is_ascii_alphanumeric() => Err(Unread::Invalid(INVALID_ESCAPE)),
            other => Ok(other),
        }
    }

    /// The character a range ends at once its `-` is read.
    fn range_end(&mut self) -> Result<char, Unread> {
        match self.next() {
            None => Err(Unread::Invalid(UNBALANCED_BRACKETS)),
            Some('\\') => {
                let escaped: char = self.next().ok_or(Unread::Invalid(INVALID_ESCAPE))?;
                match class_escape(escaped) {
                    Some(_) => Err(Unread::Invalid(CHARACTER_RANGE)),
                    None => self.escaped_character(escaped),
                }
            }
            Some('[') if matches!(self.peek(), Some(':' | '.' | '=')) => Err(Unread::Unsupported(
                "a range ending at a class, collating element or equivalence class",
            )),
            Some(high) => Ok(high),
        }
    }
}

/// `member` as the regex crate and RE2 read it inside a class, with the other case of its ASCII letters when `insensitive`.
fn written_member(member: Member, insensitive: bool) -> String {
    match member {
        Member::Class("cntrl") => CONTROL_RANGES.to_owned(),
        Member::Class(class) => format!("[:{class}:]"),
        Member::Character(character) => {
            let mut written: String = literal(character);
            if insensitive && character.is_ascii_alphabetic() {
                written.push(swapped(character));
            }
            written
        }
        Member::Range(low, high) => {
            let mut written: String = format!("{}-{}", literal(low), literal(high));
            if insensitive {
                for (first, last) in [('a', 'z'), ('A', 'Z')] {
                    let (from, to): (char, char) = (low.max(first), high.min(last));
                    if from <= to {
                        written.push_str(&format!("{}-{}", swapped(from), swapped(to)));
                    }
                }
            }
            written
        }
    }
}

/// An ASCII letter in its other case.
fn swapped(letter: char) -> char {
    match letter.is_ascii_lowercase() {
        true => letter.to_ascii_uppercase(),
        false => letter.to_ascii_lowercase(),
    }
}

/// The POSIX class a class escape's letter stands for: `\d`, `\s` and `\w`, and their negations in upper case.
pub(crate) fn class_escape(letter: char) -> Option<&'static str> {
    match letter.to_ascii_lowercase() {
        'd' => Some("digit"),
        's' => Some("space"),
        'w' => Some("word"),
        _ => None,
    }
}

/// `character` as text the regex crate and RE2 read as itself, escaped where it is syntax.
pub(crate) fn literal(character: char) -> String {
    match REGEX_META_CHARACTERS.contains(character) {
        true => format!("\\{character}"),
        false => character.to_string(),
    }
}
