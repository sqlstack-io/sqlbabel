//! Models.

use sqlbabel_syntax::tokens::models::Span;

/// What a dialect scanner's token is, as the shared token types tell tokens apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScannedKind {
    /// An unquoted word: a keyword where the dialect reads it as one, else a name.
    Word,
    /// A quoted name.
    QuotedIdentifier,
    /// A string literal.
    String,
    /// A numeric literal.
    Number,
    /// An operator or punctuation, typed as the shared tokenizer types its text.
    Symbol,
    /// A `/*+ ... */` hint; its text is the hint's body, trimmed.
    Hint,
}

/// One token of a dialect's own scanner, in the shared tree's terms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedToken {
    pub kind: ScannedKind,
    /// The text the shared token keeps: a word or symbol as written, a name or string decoded.
    pub text: String,
    /// The range in characters, with the line and column after the token.
    pub span: Span,
}
