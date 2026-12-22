//! `is_keyword`: whether a word is one of ClickHouse's keywords.

use crate::keywords::constants::KEYWORDS;

/// Whether ClickHouse's parser reads `word`, upper-cased, as a keyword or part of one.
pub fn is_keyword(word: &str) -> bool {
    match KEYWORDS.binary_search(&word) {
        Ok(_index) => true,
        Err(_not_a_keyword) => false,
    }
}
