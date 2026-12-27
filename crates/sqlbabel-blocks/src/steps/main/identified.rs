//! `identified`: match an identified raise to its template.

use sqlbabel_diagnostics::failures::constants::RAISE_ID_DIGITS;

/// Whether `text` is the template's `<tag>#?: <message>` raise with its site identified.
pub fn identified(text: &str, template: &str) -> bool {
    let Some((tag, message)) = template.split_once("#?: ") else {
        return false;
    };
    text.strip_prefix(tag)
        .and_then(|rest| rest.strip_prefix('#'))
        .and_then(|rest| rest.split_at_checked(RAISE_ID_DIGITS))
        .is_some_and(|(id, rest)| {
            id.bytes().all(|b| b.is_ascii_hexdigit()) && rest.strip_prefix(": ") == Some(message)
        })
}
