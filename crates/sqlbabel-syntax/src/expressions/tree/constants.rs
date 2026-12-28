//! Constants of expressions.

/// Source spellings whose meaning is already carried by other fields of the same node.
pub const SPELLING_ONLY_FIELDS: &[(&str, &str)] =
    &[("identifier", "quote_delimiter"), ("select", "limit_comma")];

/// Name of the analysis-only function asserting an expression's type where it is unknown.
pub const TYPED_EXPRESSION_FUNCTION: &str = "__polyglot_typed";

/// Name of the analysis-only function asserting that an expression has another's type.
pub const TYPED_LIKE_EXPRESSION_FUNCTION: &str = "__polyglot_typed_like";
