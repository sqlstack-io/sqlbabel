//! `is_reserved_keyword`: whether Snowflake fully reserves a word.

use crate::parser::_helpers::statements::analyze::snowflake_reserved_word;

/// Whether `word`, in any case, is fully reserved in Snowflake; position-limited keywords such as `INNER` are not.
pub fn is_reserved_keyword(word: &str) -> bool {
    snowflake_reserved_word(word)
}
