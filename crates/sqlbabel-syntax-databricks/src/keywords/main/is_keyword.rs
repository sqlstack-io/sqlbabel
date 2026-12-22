//! `is_keyword`: whether a word is one of Spark's keywords.

use crate::keywords::constants::KEYWORDS;

/// Whether Spark's grammar reads `word`, upper-cased, as a keyword in some position.
pub fn is_keyword(word: &str) -> bool {
    match KEYWORDS.binary_search(&word) {
        Ok(_index) => true,
        Err(_not_a_keyword) => false,
    }
}
