//! `ipv6_words`: the eight words of IPv6 text `s`.

/// Expand a single `::` before masking individual 16-bit words.
pub(crate) fn ipv6_words() -> String {
    let side = |i| {
        format!(
            "CASE WHEN coalesce(string_split(s,'::')[{i}], '') = '' THEN []::VARCHAR[] ELSE string_split(string_split(s,'::')[{i}], ':') END"
        )
    };
    let (left, right) = (side(1), side(2));
    format!(
        "({left}) || list_resize([]::VARCHAR[],8 - len({left}) - len({right}),'0') || ({right})"
    )
}
