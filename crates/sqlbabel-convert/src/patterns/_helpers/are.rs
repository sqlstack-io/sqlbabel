//! A PostgreSQL advanced regular expression, read as a match test and written for the regex crate and RE2.

use crate::patterns::_helpers::brackets::{class_escape, escaped_character, literal};
use crate::patterns::constants::{
    ARE_ESCAPE_DIGITS, ARE_REPEAT_LIMIT, BACKREFERENCE_NUMBER, INVALID_ESCAPE, OCTAL_ENTRY_DIGITS,
    OCTAL_ENTRY_LIMIT, QUANTIFIER_OPERAND, REPETITION_COUNT, UNBALANCED_BRACES,
    UNBALANCED_PARENTHESES,
};
use crate::patterns::models::Unread;

/// What the reader last wrote, which decides whether a quantifier may follow.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Last {
    /// The start of the pattern, a group or an alternative: nothing to quantify.
    Start,
    /// An atom, which a quantifier may follow.
    Atom,
    /// An anchor, which PostgreSQL refuses to quantify.
    Anchor,
    /// A quantifier, which PostgreSQL refuses to quantify again.
    Quantifier,
}

/// A pattern being read: its characters, where reading is, and what is written so far.
pub(crate) struct Reader {
    characters: Vec<char>,
    at: usize,
    written: String,
    insensitive: bool,
    depth: usize,
    /// How many capturing groups the pattern has opened so far.
    groups: u32,
    last: Last,
}

impl Reader {
    /// A reader of `pattern`, folding ASCII letters when `insensitive`.
    pub(crate) fn new(pattern: &str, insensitive: bool) -> Self {
        Reader {
            characters: pattern.chars().collect(),
            at: 0,
            written: String::new(),
            insensitive,
            depth: 0,
            groups: 0,
            last: Last::Start,
        }
    }

    /// The character after the one read last, without reading it.
    pub(crate) fn peek(&self) -> Option<char> {
        self.characters.get(self.at).copied()
    }

    /// The character `ahead` places after the next one, without reading it.
    pub(crate) fn peek_at(&self, ahead: usize) -> Option<char> {
        self.characters.get(self.at + ahead).copied()
    }

    /// The next character, read.
    pub(crate) fn next(&mut self) -> Option<char> {
        let next: Option<char> = self.peek();
        self.at += usize::from(next.is_some());
        next
    }

    /// Whether the regular expression folds ASCII letters.
    pub(crate) fn insensitive(&self) -> bool {
        self.insensitive
    }

    /// The whole pattern written, or why it is not read.
    pub(crate) fn read(mut self) -> Result<String, Unread> {
        if self.characters.starts_with(&['*', '*', '*']) {
            return Err(Unread::Unsupported("a director such as ***= or ***:"));
        }
        while let Some(character) = self.next() {
            self.read_item(character)?;
        }
        match self.depth {
            0 => Ok(self.written),
            _ => Err(Unread::Invalid(UNBALANCED_PARENTHESES)),
        }
    }

    /// One item of the pattern, starting at `character`.
    fn read_item(&mut self, character: char) -> Result<(), Unread> {
        match character {
            '(' => self.open_group(),
            ')' => {
                self.depth = self
                    .depth
                    .checked_sub(1)
                    .ok_or(Unread::Invalid(UNBALANCED_PARENTHESES))?;
                self.write(")", Last::Atom);
                Ok(())
            }
            '|' => {
                self.write("|", Last::Start);
                Ok(())
            }
            '^' | '$' => {
                self.write(&character.to_string(), Last::Anchor);
                Ok(())
            }
            '*' | '+' | '?' => self.quantifier(&character.to_string()),
            '{' => match self.peek() {
                Some(digit) if digit.is_ascii_digit() => self.bound(),
                _ => {
                    self.write(r"\{", Last::Atom);
                    Ok(())
                }
            },
            '[' => {
                let class: String = self.bracket()?;
                self.write(&class, Last::Atom);
                Ok(())
            }
            '.' => {
                self.write(".", Last::Atom);
                Ok(())
            }
            '\\' => self.escape(),
            other => {
                let text: String = self.folded(other);
                self.write(&text, Last::Atom);
                Ok(())
            }
        }
    }

    /// A `(` group: capturing, or `(?:` non-capturing; any other `(?` construct is not read.
    fn open_group(&mut self) -> Result<(), Unread> {
        if self.peek() == Some('?') {
            if self.peek_at(1) != Some(':') {
                return Err(Unread::Unsupported(
                    "an embedded option, comment or lookaround",
                ));
            }
            self.at += 2;
            self.write("(?:", Last::Start);
        } else {
            self.groups += 1;
            self.write("(", Last::Start);
        }
        self.depth += 1;
        Ok(())
    }

    /// The quantifier `written` after an atom, made lazy by a following `?`.
    fn quantifier(&mut self, written: &str) -> Result<(), Unread> {
        if self.last != Last::Atom {
            return Err(Unread::Invalid(QUANTIFIER_OPERAND));
        }
        let lazy: bool = self.peek() == Some('?');
        self.at += usize::from(lazy);
        let suffix: &str = if lazy { "?" } else { "" };
        self.write(&format!("{written}{suffix}"), Last::Quantifier);
        Ok(())
    }

    /// A bound `{m}`, `{m,}` or `{m,n}` once its `{` is read, each count at most PostgreSQL's limit and `m` at most `n`.
    fn bound(&mut self) -> Result<(), Unread> {
        let least: u32 = self.count()?;
        let most: Option<Option<u32>> = match self.next() {
            Some('}') => None,
            Some(',') if self.peek() == Some('}') => {
                self.at += 1;
                Some(None)
            }
            Some(',') => {
                let most: u32 = self.count()?;
                match self.next() {
                    Some('}') => Some(Some(most)),
                    Some(_) => return Err(Unread::Invalid(REPETITION_COUNT)),
                    None => return Err(Unread::Invalid(UNBALANCED_BRACES)),
                }
            }
            Some(_) => return Err(Unread::Invalid(REPETITION_COUNT)),
            None => return Err(Unread::Invalid(UNBALANCED_BRACES)),
        };
        if most.flatten().is_some_and(|most| most < least) {
            return Err(Unread::Invalid(REPETITION_COUNT));
        }
        let written: String = match most {
            None => format!("{{{least}}}"),
            Some(None) => format!("{{{least},}}"),
            Some(Some(most)) => format!("{{{least},{most}}}"),
        };
        self.quantifier(&written)
    }

    /// A repetition count of a bound, at most PostgreSQL's limit.
    fn count(&mut self) -> Result<u32, Unread> {
        let mut digits: String = String::new();
        while let Some(digit) = self.peek().filter(char::is_ascii_digit) {
            digits.push(digit);
            self.at += 1;
        }
        match (digits.parse::<u32>(), self.peek()) {
            (Ok(count), _) if count <= ARE_REPEAT_LIMIT => Ok(count),
            (Err(_), None) => Err(Unread::Invalid(UNBALANCED_BRACES)),
            (Ok(_) | Err(_), _) => Err(Unread::Invalid(REPETITION_COUNT)),
        }
    }

    /// An escape once its `\` is read: a class escape, an anchor, a character entry, or an escaped character.
    fn escape(&mut self) -> Result<(), Unread> {
        let escaped: char = self.next().ok_or(Unread::Invalid(INVALID_ESCAPE))?;
        if let Some(class) = class_escape(escaped) {
            let written: String = match escaped.is_ascii_uppercase() {
                true => format!("[^[:{class}:]]"),
                false => format!("[[:{class}:]]"),
            };
            self.write(&written, Last::Atom);
            return Ok(());
        }
        if escaped.is_ascii_digit() {
            return self.numeric_escape(escaped);
        }
        match escaped {
            'A' => self.write(r"\A", Last::Anchor),
            'Z' => self.write(r"\z", Last::Anchor),
            _ => {
                let character: char = escaped_character(escaped)?;
                let text: String = self.folded(character);
                self.write(&text, Last::Atom);
            }
        }
        Ok(())
    }

    /// An escape of digits once its `\` and `first` digit are read, as PostgreSQL's lexer reads one. A single digit other than `0` is a backreference, and so is a longer run whose decimal value, counted in 32 bits as PostgreSQL counts it, names a group opened so far. Any other run is an octal character entry of up to three octal digits, one fewer when three pass 0xFF, and the digits after it are text: `\12` is a newline, `\18` is U+0001 then `8`, and `\400` is a space then `0`.
    fn numeric_escape(&mut self, first: char) -> Result<(), Unread> {
        let start: usize = self.at - 1;
        let digits: Vec<u32> = self.characters[start..]
            .iter()
            .take(ARE_ESCAPE_DIGITS)
            .map_while(|digit| digit.to_digit(10))
            .collect();
        let number: u32 = digits.iter().fold(0, |number: u32, digit| {
            number.wrapping_mul(10).wrapping_add(*digit)
        });
        let names_group: bool =
            i32::try_from(number).is_ok_and(|number| number > 0) && number <= self.groups;
        if first != '0' && (digits.len() == 1 || names_group) {
            return Err(match names_group {
                true => Unread::Unsupported("a backreference"),
                false => Unread::Invalid(BACKREFERENCE_NUMBER),
            });
        }
        let octal: Vec<u32> = self.characters[start..]
            .iter()
            .take(OCTAL_ENTRY_DIGITS)
            .map_while(|digit| digit.to_digit(8))
            .collect();
        if octal.is_empty() {
            return Err(Unread::Invalid(INVALID_ESCAPE));
        }
        let value: u32 = octal.iter().fold(0, |value, digit| value * 8 + digit);
        let (value, read): (u32, usize) = match value > OCTAL_ENTRY_LIMIT {
            true => (value >> 3, octal.len() - 1),
            false => (value, octal.len()),
        };
        self.at = start + read;
        let text: String = match char::from_u32(value) {
            Some(letter) if letter.is_ascii_alphabetic() => self.folded(letter),
            _ => format!(r"\x{value:02X}"),
        };
        self.write(&text, Last::Atom);
        Ok(())
    }

    /// `character` as text: both its cases in a class when the expression folds ASCII letters and it is one.
    fn folded(&self, character: char) -> String {
        match self.insensitive && character.is_ascii_alphabetic() {
            true => format!(
                "[{}{}]",
                character.to_ascii_lowercase(),
                character.to_ascii_uppercase()
            ),
            false => literal(character),
        }
    }

    /// `text` written, `last` now what it ends with.
    fn write(&mut self, text: &str, last: Last) {
        self.written.push_str(text);
        self.last = last;
    }
}
