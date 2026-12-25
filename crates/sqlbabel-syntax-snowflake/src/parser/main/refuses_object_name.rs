//! `refuses_object_name`: whether Snowflake refuses a word unquoted as an object name part.

use crate::parser::_helpers::statements::analyze::snowflake_reserved_object_name;

/// Whether Snowflake refuses `word`, in any case, unquoted as an object name part: every reserved keyword but WINDOW.
pub fn refuses_object_name(word: &str) -> bool {
    snowflake_reserved_object_name(word)
}
