//! The shared tokenizer and keyword types that scanned tokens are typed by.

use std::collections::HashMap;
use std::sync::LazyLock;

use sqlbabel_syntax::tokens::models::TokenType;

use crate::tokens::models::{Tokenizer, TokenizerConfig};

/// The shared tokenizer, which types each operator and punctuation text.
pub(crate) static SHARED_TOKENIZER: LazyLock<Tokenizer> = LazyLock::new(Tokenizer::default_config);

/// The shared token type of each keyword, by its upper-cased text.
pub(crate) static SHARED_KEYWORDS: LazyLock<HashMap<String, TokenType>> =
    LazyLock::new(|| TokenizerConfig::default().keywords);
