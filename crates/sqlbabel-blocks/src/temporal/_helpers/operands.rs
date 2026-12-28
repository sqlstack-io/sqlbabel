//! Evaluating an operand once where repeating it would grow the emitted SQL.

/// Whether repeating a column or a literal is cheaper than binding it.
pub(crate) fn inline(value: &str) -> bool {
    let column = value
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'"'));
    let literal = value
        .strip_prefix('\'')
        .and_then(|inner| inner.strip_suffix('\''))
        .is_some_and(|inner| !inner.contains('\''));
    column || literal
}

/// `body` over `value`, inline when it is a plain column or literal, else bound once as `name`.
pub(crate) fn once(value: &str, name: &str, body: impl Fn(&str) -> String) -> String {
    match inline(value) {
        true => body(value),
        false => format!(
            "list_transform([{value}], lambda {name}: {})[1]",
            body(name)
        ),
    }
}
