//! `divergence_error`: whether an error is a declared divergence's failure.

use sqlbabel_diagnostics::failures::constants::RAISE_ID_MARKER;
use sqlbabel_policy::policy::models::Policy;

/// How `error` is `divergence`'s failure: its guard's tag, or a declared native error pattern.
pub(crate) fn divergence_error(error: &str, divergence: &str, policy: &Policy) -> Option<String> {
    if error.contains(&format!("'{divergence}: "))
        || error.contains(&format!("'{divergence}{RAISE_ID_MARKER}"))
    {
        return Some(format!("the {divergence} guard's raise"));
    }
    let first_line = error.lines().next().unwrap_or_default();
    policy
        .divergences
        .get(divergence)?
        .native_errors
        .iter()
        .find(|pattern| matches_pattern(first_line, pattern))
        .map(|pattern| format!("DuckDB error matching `{pattern}`"))
}

/// Whether `text` matches `pattern` from its start, `*` standing for any run of characters.
fn matches_pattern(text: &str, pattern: &str) -> bool {
    let mut parts = pattern.split('*');
    let Some(first) = parts.next() else {
        return true;
    };
    let Some(mut rest) = text.strip_prefix(first) else {
        return false;
    };
    for part in parts {
        match rest.find(part) {
            Some(position) => rest = &rest[position + part.len()..],
            None => return false,
        }
    }
    pattern.ends_with('*') || rest.is_empty()
}
