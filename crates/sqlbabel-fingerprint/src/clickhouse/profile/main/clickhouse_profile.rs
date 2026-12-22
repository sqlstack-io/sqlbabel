//! `clickhouse_profile`: how ClickHouse SQL is fingerprinted.

use crate::clickhouse::profile::_helpers::parsed::clickhouse_parsed;
use crate::clickhouse::profile::_helpers::texts::clickhouse_texts;
use crate::dialects::main::is_generic_reserved::is_generic_reserved;
use crate::dialects::models::FingerprintProfile;

/// ClickHouse SQL's fingerprint profile: its own lexer's tokens, folding generic reserved words and calls only where its parser reads them the same upper-cased, as ClickHouse compares names and most function names by case.
pub(crate) fn clickhouse_profile() -> FingerprintProfile {
    FingerprintProfile {
        texts: clickhouse_texts,
        is_reserved: is_generic_reserved,
        folds_in_context: |_, _| false,
        parse: Some(clickhouse_parsed),
    }
}
