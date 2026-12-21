//! Test case types for the scanner.

use sqlbabel_syntax::tokens::models::TokenType;

/// An input and its shared tokens (type, text, character range), or none for a tokenize error.
pub(crate) struct DialectTokensTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_tokens: Option<Vec<(TokenType, &'static str, usize, usize)>>,
}
