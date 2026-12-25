//! `ipv6_text`: IPv6 words joined and compressed.

/// Compress only the first longest zero run, never a single zero.
pub(crate) fn ipv6_text(words: &str) -> String {
    let compressed = "regexp_replace(regexp_replace(CASE WHEN r IS NULL THEN w ELSE regexp_replace(w, ':' || repeat('0:', r), '::') END, '^:([^:])', '\\1'), '([^:]):$', '\\1')";
    format!(
        "list_transform([':' || array_to_string({words}, ':') || ':'], lambda w: list_transform([list_max(list_filter(range(2,9), lambda n: contains(w, ':' || repeat('0:', n))))], lambda r: {compressed})[1])[1]"
    )
}
