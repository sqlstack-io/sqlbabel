//! `class_text`: a lowering's SQL with its numeric literals blanked, the structure a step's type class groups by.

/// `sql` with each numeric literal outside quotes replaced by `#`, so lowerings that differ only in type-derived numbers share one structure. Digits inside an identifier or a quoted string stay as they are.
pub fn class_text(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut quote: Option<char> = None;
    let mut word = false;
    let mut chars = sql.char_indices().peekable();
    while let Some((_, c)) = chars.next() {
        if let Some(open) = quote {
            quote = (c != open).then_some(open);
            out.push(c);
            continue;
        }
        if c == '\'' || c == '"' {
            quote = Some(c);
            word = false;
            out.push(c);
            continue;
        }
        if !c.is_ascii_digit() || word {
            word = c.is_ascii_alphanumeric() || c == '_';
            out.push(c);
            continue;
        }
        let mut dotted = false;
        while let Some(&(at, next)) = chars.peek() {
            let fraction =
                next == '.' && !dotted && sql[at + 1..].starts_with(|d: char| d.is_ascii_digit());
            if !next.is_ascii_digit() && !fraction {
                break;
            }
            dotted |= next == '.';
            chars.next();
        }
        out.push('#');
    }
    out
}
