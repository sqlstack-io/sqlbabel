//! `shared_tokens`: a dialect scanner's tokens as the shared tokenizer's token types.

use sqlbabel_syntax::tokens::models::{Token, TokenType};

use crate::scanned::_helpers::token_types::{SHARED_KEYWORDS, SHARED_TOKENIZER};
use crate::scanned::models::{ScannedKind, ScannedToken};

/// `scanned` as shared tokens; a word is a keyword only when `is_keyword` holds for it upper-cased.
pub fn shared_tokens(
    scanned: impl IntoIterator<Item = ScannedToken>,
    is_keyword: impl Fn(&str) -> bool,
) -> Vec<Token> {
    scanned
        .into_iter()
        .map(|token| {
            let token_type: TokenType = match token.kind {
                ScannedKind::Word => word_type(&token.text, &is_keyword),
                ScannedKind::QuotedIdentifier => TokenType::QuotedIdentifier,
                ScannedKind::String => TokenType::String,
                ScannedKind::Number => TokenType::Number,
                ScannedKind::Symbol => symbol_type(&token.text),
                ScannedKind::Hint => TokenType::Hint,
            };
            Token::new(token_type, token.text, token.span)
        })
        .collect()
}

fn word_type(word: &str, is_keyword: &impl Fn(&str) -> bool) -> TokenType {
    let upper: String = word.to_ascii_uppercase();
    if !is_keyword(&upper) {
        return TokenType::Var;
    }
    SHARED_KEYWORDS
        .get(&upper)
        .copied()
        .unwrap_or(TokenType::Var)
}

fn symbol_type(text: &str) -> TokenType {
    match SHARED_TOKENIZER.tokenize(text).as_deref() {
        Ok([token]) => token.token_type,
        _ => TokenType::Unknown,
    }
}
