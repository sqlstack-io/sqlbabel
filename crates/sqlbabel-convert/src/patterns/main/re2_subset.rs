//! Whether a pattern is of the syntax RE2 and the regex crate read alike.

use std::num::IntErrorKind;

use crate::patterns::_helpers::re2::unnested;
use crate::patterns::constants::RE2_REPEAT_LIMIT;
use crate::patterns::main::regex_groups::regex_groups;

/// Whether a known pattern is of the syntax RE2 and the regex crate read alike: no class set operators, which RE2 reads as literals, no nested class or `\<` and `\>`, no count past RE2's limit, balanced unnamed groups, and a pattern the regex crate accepts.
pub fn re2_subset(pattern: &str) -> bool {
    let rust_only = ["&&", "--", "~~"].iter().any(|set| pattern.contains(set))
        || pattern
            .split(['{', ',', '}'])
            .any(|part| match part.parse::<u32>() {
                Ok(count) => count > RE2_REPEAT_LIMIT,
                Err(error) => matches!(error.kind(), IntErrorKind::PosOverflow),
            });
    if rust_only
        || !unnested(pattern)
        || regex_groups(pattern).is_none()
        || regex::Regex::new(pattern).is_err()
    {
        return false;
    }
    true
}
