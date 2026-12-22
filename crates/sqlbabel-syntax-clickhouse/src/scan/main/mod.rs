//! `scan`: the tokens the parser reads; `lex`: every token, blanks and comments included.

pub(crate) mod decoded_bytes;
pub mod dialect_tokens;
pub mod heredoc;
pub mod lex;
pub mod scan;
pub mod unquote;
