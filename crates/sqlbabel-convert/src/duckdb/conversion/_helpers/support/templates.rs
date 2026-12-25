//! Filling a step lowering's placeholders, such as `{array}` and `{guard.0}`.

/// `template` with each `{name}` of `values` replaced by its text in one pass, so a value whose own text spells a placeholder stays as written; braces around any other text stay.
pub(crate) fn filled(template: &str, values: &[(String, String)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let found: Option<(&String, usize)> = match after.find('}') {
            Some(close) => value_of(values, &after[..close]).map(|text| (text, close)),
            None => None,
        };
        match found {
            Some((text, close)) => {
                out.push_str(text);
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The text of placeholder `name` in `values`, if it is one.
fn value_of<'a>(values: &'a [(String, String)], name: &str) -> Option<&'a String> {
    for (placeholder, text) in values {
        if placeholder == name {
            return Some(text);
        }
    }
    None
}
