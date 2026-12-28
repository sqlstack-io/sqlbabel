//! `strict_statements`: the statements of `sql`, refusing on any parse error or uncovered byte.

use sqlbabel_syntax::expressions::tree::models::Expression;
use sqlbabel_syntax::guard::models::ParseOptions;
use sqlbabel_syntax::tokens::models::Span;
use sqlbabel_syntax::tokens::models::{CallMode, Dialect};
use sqlbabel_tokenize::lossless::main::lossless_tokens::lossless_tokens;

use crate::modes::errors::StrictFailure;
use crate::parser::_helpers::support::dialects::dialect_type;

/// The statements of `sql`, coverage checked over the tokens read; inlined so `parse_strict` holds it.
#[inline(always)]
pub(crate) fn strict_statements(
    sql: &str,
    dialect: Dialect,
    options: &ParseOptions,
    mode: CallMode,
) -> Result<(Vec<Expression>, Vec<Span>), StrictFailure> {
    let parser = crate::parser::models::Dialect::get(dialect_type(dialect)?);
    let (statements, read) = parser.parse_reading_tokens(sql, options, mode)?;
    lossless_tokens(sql, &read.tokens, parser.tokenizer.nested_comments())?;
    Ok((statements, read.opaque))
}
