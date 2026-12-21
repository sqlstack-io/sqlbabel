//! `dialect_tokens`: Databricks' tokens as the shared token types, keywords as Spark reads them.

use sqlbabel_syntax::tokens::errors::Error;
use sqlbabel_syntax::tokens::models::{Span, Token};
use sqlbabel_syntax::tokens::types::Result;
use sqlbabel_tokenize::{ScannedKind, ScannedToken, shared_tokens};

use crate::keywords::main::is_keyword::is_keyword;
use crate::scan::main::scan::scan;
use crate::scan::models::{Token as ScanToken, TokenKind};

/// The tokens of `sql` as the shared token types, with character spans; a lexical fault is an error.
///
/// A `/*+ ... */` hint is one `Hint` token holding its body, as the shared tokenizer gives it.
pub fn dialect_tokens(sql: &str) -> Result<Vec<Token>> {
    let mut scanned: Vec<ScannedToken> = Vec::new();
    let mut hint: Option<ScanToken> = None;
    for token in scan(sql) {
        if let Some(open) = hint.take() {
            match token.kind {
                TokenKind::HintEnd => scanned.push(ScannedToken {
                    kind: ScannedKind::Hint,
                    text: sql[open.end..token.start].trim().to_owned(),
                    span: Span {
                        start: open.span.start,
                        ..token.span
                    },
                }),
                TokenKind::Fault(_) => return Err(Error::tokenize(token.value, token.span)),
                _ => hint = Some(open),
            }
            continue;
        }
        let kind: ScannedKind = match token.kind {
            TokenKind::HintStart => {
                hint = Some(token);
                continue;
            }
            TokenKind::Word => ScannedKind::Word,
            TokenKind::Quoted => ScannedKind::QuotedIdentifier,
            TokenKind::String { .. } | TokenKind::DollarString => ScannedKind::String,
            TokenKind::Number(_) => ScannedKind::Number,
            TokenKind::Op | TokenKind::Char(_) | TokenKind::HintEnd => ScannedKind::Symbol,
            TokenKind::Fault(_) => return Err(Error::tokenize(token.value, token.span)),
        };
        scanned.push(ScannedToken {
            kind,
            text: token.value,
            span: token.span,
        });
    }
    match hint {
        Some(open) => Err(Error::tokenize("Unterminated hint", open.span)),
        None => Ok(shared_tokens(scanned, is_keyword)),
    }
}
