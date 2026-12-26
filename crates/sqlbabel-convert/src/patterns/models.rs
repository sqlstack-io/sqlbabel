//! Why a pattern is not read.

/// Why a PostgreSQL pattern has no pattern the regex crate and RE2 match alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    /// PostgreSQL refuses the pattern with SQLSTATE 2201B: the message it gives after `invalid regular expression: `.
    Invalid(&'static str),
    /// PostgreSQL reads the pattern, but no rule reads it alike: the construct it uses.
    Unsupported(&'static str),
    /// PostgreSQL refuses a SIMILAR TO pattern's escape with this SQLSTATE and message.
    Escape(&'static str, &'static str),
}
