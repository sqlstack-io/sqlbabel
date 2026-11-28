//! Errors of modes.

use sqlbabel_syntax::tokens::errors::Error;
use sqlbabel_tokenize::lossless::errors::TokenizeFailure;

/// Why strict parsing refused the input.
#[derive(Debug, thiserror::Error)]
pub enum StrictFailure {
    /// The parser rejected the input.
    #[error(transparent)]
    Parse(#[from] Error),
    /// The input does not split into lossless tokens.
    #[error(transparent)]
    Tokens(#[from] TokenizeFailure),
}
