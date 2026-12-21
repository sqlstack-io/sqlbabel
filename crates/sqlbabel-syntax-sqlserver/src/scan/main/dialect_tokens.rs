//! `dialect_tokens`: Transact-SQL's tokens as the shared token types, keywords as SQL Server reads them.

use sqlbabel_syntax::tokens::errors::Error;
use sqlbabel_syntax::tokens::models::Token;
use sqlbabel_syntax::tokens::types::Result;
use sqlbabel_tokenize::{ScannedKind, ScannedToken, shared_tokens};

use crate::keywords::main::keyword_status::keyword_status;
use crate::scan::main::scan::scan;
use crate::scan::models::{Token as ScanToken, TokenKind};

/// The tokens of `sql` as the shared token types, with character spans; a lexical fault is an error.
///
/// An `@variable` is a name, as an unquoted word that is no keyword is.
pub fn dialect_tokens(sql: &str) -> Result<Vec<Token>> {
    let scanned: Vec<ScannedToken> = scan(sql)
        .into_iter()
        .map(scanned)
        .collect::<Result<Vec<ScannedToken>>>()?;
    Ok(shared_tokens(scanned, |word| {
        keyword_status(word).is_some()
    }))
}

fn scanned(token: ScanToken) -> Result<ScannedToken> {
    let kind: ScannedKind = match token.kind {
        TokenKind::Word | TokenKind::Variable => ScannedKind::Word,
        TokenKind::Quoted(_) => ScannedKind::QuotedIdentifier,
        TokenKind::String { .. } => ScannedKind::String,
        TokenKind::Number(_) => ScannedKind::Number,
        TokenKind::Op | TokenKind::Char(_) => ScannedKind::Symbol,
        TokenKind::Fault(_) => return Err(Error::tokenize(token.value, token.span)),
    };
    Ok(ScannedToken {
        kind,
        text: token.value,
        span: token.span,
    })
}
