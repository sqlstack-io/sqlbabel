use std::sync::Arc;

use sqlbabel_syntax::guard::main::enforce_lexed_tokens::enforce_lexed_tokens;
use sqlbabel_syntax::guard::main::enforce_parser_token_stats::enforce_parser_token_stats;
use sqlbabel_syntax::tokens::models::{ParserTokenText, Token, TokenType};
use sqlbabel_syntax::ComplexityGuardOptions;

use crate::tokens::models::Tokenizer;
use crate::tokens::models::TokenizerConfig;

pub(crate) fn backslash_escapes(follow: &[char]) -> TokenizerConfig {
    let mut config = TokenizerConfig::default();
    config.string_escapes.push('\\');
    config.escape_follow_chars = follow.to_vec();
    config
}

pub(crate) fn terminal_backslash_recovery() -> TokenizerConfig {
    let mut config = TokenizerConfig::default();
    config.string_escapes.push('\\');
    config.recover_terminal_backslash_quote = true;
    config
}

pub(crate) fn underscore_numbers() -> TokenizerConfig {
    TokenizerConfig {
        numbers_can_be_underscore_separated: true,
        ..TokenizerConfig::default()
    }
}

pub(crate) fn typed_texts(
    config: TokenizerConfig,
    sql: &str,
) -> Result<Vec<(TokenType, String)>, String> {
    Tokenizer::new(config)
        .tokenize(sql)
        .map(|tokens| {
            tokens
                .into_iter()
                .map(|token| (token.token_type, token.text))
                .collect()
        })
        .map_err(|error| error.to_string())
}

pub(crate) fn trailing_comments(sql: &str) -> Vec<Vec<String>> {
    Tokenizer::default()
        .tokenize(sql)
        .expect("the query tokenizes")
        .into_iter()
        .map(|token| token.trailing_comments)
        .collect()
}

pub(crate) fn fast_path_matches_character_path(sql: &str) -> bool {
    let tokenizer = Tokenizer::default();
    tokenizer.tokenize(sql).expect("the query tokenizes")
        == tokenizer
            .tokenize_without_ascii_fast_path(sql)
            .expect("the query tokenizes without the fast path")
}

pub(crate) fn parser_tokens_match_public_tokens(sql: &str) -> bool {
    let tokenizer = Tokenizer::default();
    let public = tokenizer.tokenize(sql).expect("the query tokenizes");
    let source: Arc<str> = Arc::from(sql);
    let (parser, stats) = tokenizer
        .tokenize_for_parser(&source)
        .expect("the query tokenizes for the parser");
    let materialized: Vec<Token> = parser
        .iter()
        .map(|token| Token {
            token_type: token.token_type,
            text: token.text_owned(),
            span: token.span,
            comments: token.comments.clone(),
            trailing_comments: token.trailing_comments.clone(),
        })
        .collect();
    materialized == public && stats.token_count == public.len()
}

pub(crate) fn parser_tokens_borrow_source(sql: &str) -> bool {
    let source: Arc<str> = Arc::from(sql);
    let (tokens, _) = Tokenizer::default()
        .tokenize_for_parser(&source)
        .expect("the query tokenizes for the parser");
    tokens
        .iter()
        .all(|token| matches!(&token.text, ParserTokenText::Source { .. }))
}

pub(crate) fn guard_errors(
    sql: &str,
    options: &ComplexityGuardOptions,
) -> (Result<(), String>, Result<(), String>) {
    let sql: Arc<str> = Arc::from(sql);
    let tokenizer = Tokenizer::default();
    let public_tokens = tokenizer.tokenize(&sql).expect("the query tokenizes");
    let (parser_tokens, stats) = tokenizer
        .tokenize_for_parser(&sql)
        .expect("the query tokenizes for the parser");
    (
        enforce_parser_token_stats(&parser_tokens, &stats, options).map_err(|e| e.to_string()),
        enforce_lexed_tokens(&public_tokens, options).map_err(|e| e.to_string()),
    )
}
