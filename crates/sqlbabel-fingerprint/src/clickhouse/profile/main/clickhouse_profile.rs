//! `clickhouse_profile`: how ClickHouse SQL is fingerprinted.

use crate::clickhouse::profile::_helpers::texts::clickhouse_texts;
use crate::dialects::main::is_generic_reserved::is_generic_reserved;
use crate::dialects::models::FingerprintProfile;

/// ClickHouse SQL's fingerprint profile: its tokens read by ClickHouse's own lexer, with the generic reserved words.
///
/// ClickHouse reserves no word and compares names by case, so only the keywords every dialect reserves fold.
pub(crate) fn clickhouse_profile() -> FingerprintProfile {
    FingerprintProfile {
        texts: clickhouse_texts,
        is_reserved: is_generic_reserved,
        folds_in_context: |_, _| false,
    }
}
