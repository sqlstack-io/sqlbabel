//! `is_reserved_keyword`: the keywords canonical fingerprint tokens fold to upper case.

use crate::dialects::main::profile::profile;
use crate::fingerprint::models::FingerprintDialect;

/// Whether the upper-cased `upper_word` is one of the keywords `dialect`'s fingerprint folds to upper case wherever it stands unquoted, never for a dialect built without its feature; narrower than the words a name must quote (DuckDB's `INNER` is not one), which `sqlbabel_parse::reserves_name` decides.
pub fn is_reserved_keyword(dialect: FingerprintDialect, upper_word: &str) -> bool {
    profile(dialect).is_some_and(|profile| (profile.is_reserved)(upper_word))
}
