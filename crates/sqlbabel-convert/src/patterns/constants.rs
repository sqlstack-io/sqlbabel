//! The limits and spellings the pattern readers share.

/// The largest count RE2 accepts in a counted repetition such as `a{1000}`.
pub const RE2_REPEAT_LIMIT: u32 = 1000;
/// PostgreSQL's largest repetition count in a bound, `DUPMAX`.
pub const ARE_REPEAT_LIMIT: u32 = 255;
/// How many digits of an escape PostgreSQL reads when it decides whether the escape is a backreference, also `DUPMAX`.
pub const ARE_ESCAPE_DIGITS: usize = 255;
/// How many octal digits PostgreSQL reads in an octal character entry such as `\101`.
pub const OCTAL_ENTRY_DIGITS: usize = 3;
/// The largest value an octal character entry takes: past it, PostgreSQL reads one digit fewer.
pub const OCTAL_ENTRY_LIMIT: u32 = 0xFF;
/// The bits of a control entry's character that `\cX` keeps: PostgreSQL reads `\cX` as X's code AND 0o37.
pub const CONTROL_ENTRY_BITS: u32 = 0o37;
/// The characters the regex crate reads as syntax, each written escaped where it is text.
pub const REGEX_META_CHARACTERS: &str = r"\.+*?()|[]{}^$#&-~";
/// The POSIX classes PostgreSQL names in a bracket expression; in its C locale each matches ASCII only, as the regex crate's do, but `cntrl`.
pub const POSIX_CLASSES: [&str; 14] = [
    "alnum", "alpha", "ascii", "blank", "cntrl", "digit", "graph", "lower", "print", "punct",
    "space", "upper", "xdigit", "word",
];
/// PostgreSQL's `[:cntrl:]`, which it builds from these ranges in every locale: U+0000 to U+001F and U+007F to U+009F, where the regex crate's stops at U+007F.
pub const CONTROL_RANGES: &str = r"\x00-\x1F\x7F-\x{9F}";
/// Where a SIMILAR TO pattern's reading is inside a bracket expression, past its `[` and any `^`, so a `]` ends it, as PostgreSQL's `charclass_pos` counts.
pub const INSIDE_CLASS: usize = 3;
/// Where every match of a regular expression starts: `.` matches a newline, as in PostgreSQL's default, not newline-sensitive, matching.
pub const DOT_ALL: &str = "(?s)";

/// PostgreSQL's messages for patterns it refuses.
pub const QUANTIFIER_OPERAND: &str = "quantifier operand invalid";
pub const REPETITION_COUNT: &str = "invalid repetition count(s)";
pub const INVALID_ESCAPE: &str = "invalid escape \\ sequence";
pub const CHARACTER_CLASS: &str = "invalid character class";
pub const CHARACTER_RANGE: &str = "invalid character range";
pub const UNBALANCED_BRACKETS: &str = "brackets [] not balanced";
pub const UNBALANCED_BRACES: &str = "braces {} not balanced";
pub const UNBALANCED_PARENTHESES: &str = "parentheses () not balanced";
pub const BACKREFERENCE_NUMBER: &str = "invalid backreference number";

/// SQLSTATE 2200C and PostgreSQL's message for a SIMILAR TO pattern with a third escape-double-quote.
pub const ESCAPE_QUOTES: (&str, &str) = (
    "2200C",
    "SQL regular expression may not contain more than two escape-double-quote separators",
);
/// SQLSTATE 22025 and PostgreSQL's message for an escape of more than one character.
pub const ESCAPE_LENGTH: (&str, &str) = ("22025", "invalid escape string");
