//! `dialect_tokens`: ClickHouse's tokens as the shared token types, keywords as its parser reads them.

use sqlbabel_syntax::tokens::errors::Error;
use sqlbabel_syntax::tokens::models::Token;
use sqlbabel_syntax::tokens::types::Result;
use sqlbabel_tokenize::{ScannedKind, ScannedToken, shared_tokens};

use crate::keywords::main::is_keyword::is_keyword;
use crate::scan::main::heredoc::heredoc_body;
use crate::scan::main::scan::scan;
use crate::scan::main::unquote::unquote;
use crate::scan::models::{Token as ScanToken, TokenKind};

/// The tokens of `sql` as the shared token types, with character spans; a lexical error is an error.
pub fn dialect_tokens(sql: &str) -> Result<Vec<Token>> {
    let scanned: Vec<ScannedToken> = scan(sql)
        .into_iter()
        .map(scanned)
        .collect::<Result<Vec<ScannedToken>>>()?;
    Ok(shared_tokens(scanned, is_keyword))
}

fn scanned(token: ScanToken) -> Result<ScannedToken> {
    if token.kind.is_error() {
        return Err(Error::tokenize(token.kind.error_description(), token.span));
    }
    let (kind, text): (ScannedKind, String) = match token.kind {
        TokenKind::BareWord => (ScannedKind::Word, token.value),
        TokenKind::QuotedIdentifier => (ScannedKind::QuotedIdentifier, unquote(&token.value)),
        TokenKind::StringLiteral => (ScannedKind::String, unquote(&token.value)),
        TokenKind::HereDoc => (ScannedKind::String, heredoc_body(&token.value)),
        TokenKind::Number => (ScannedKind::Number, token.value),
        _ => (ScannedKind::Symbol, token.value),
    };
    Ok(ScannedToken {
        kind,
        text,
        span: token.span,
    })
}
