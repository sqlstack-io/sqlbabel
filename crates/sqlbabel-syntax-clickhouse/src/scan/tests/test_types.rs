//! Test case types for the ClickHouse lexer.

use sqlbabel_syntax::tokens::models::TokenType;

use crate::scan::models::TokenKind;

/// An input and every token ClickHouse's own lexer makes of it: kind and byte range.
pub(crate) struct LexTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_tokens: Vec<(TokenKind, usize, usize)>,
}

/// An input and its shared tokens: type, text, and character range.
pub(crate) struct DialectTokensTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_tokens: Vec<(TokenType, &'static str, usize, usize)>,
}
