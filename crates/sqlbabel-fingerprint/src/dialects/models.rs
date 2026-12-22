//! What a dialect's fingerprint profile says.

use sqlbabel_syntax::Parsed;

use crate::dialects::types::TokenTexts;

/// How one dialect's SQL is split into tokens, which upper-cased words it reserves, and where its other keywords fold.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FingerprintProfile {
    pub(crate) texts: TokenTexts,
    pub(crate) is_reserved: fn(&str) -> bool,
    /// Whether the upper-cased word at an index, not reserved, still folds there because it acts as a keyword.
    pub(crate) folds_in_context: fn(&[String], usize) -> bool,
    /// The dialect's parse of a query, `None` when it does not parse; given, a word folds only where upper-casing it leaves the parse unchanged, since the dialect compares names and calls by case.
    pub(crate) parse: Option<fn(&str) -> Option<Parsed>>,
}
