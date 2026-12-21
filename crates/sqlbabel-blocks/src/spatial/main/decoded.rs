//! Bind the cell and its fifteen octal digits once.

/// Null input stays null even for predicates.
pub fn decoded(input: &str, result: &str) -> String {
    format!(
        "list_transform([{input}], lambda c: list_transform([right(printf('%o',c),15)], \
        lambda d: CASE WHEN c IS NULL THEN NULL ELSE {result} END)[1])[1]"
    )
}
