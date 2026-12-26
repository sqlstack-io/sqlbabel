//! `json_check`: CHECK_JSON of text, as the value a null test reads.

/// NULL for blank text, integer arrays with a trailing comma and text `parsed` reads; TRUE for a member without a value and text `parsed` makes NULL. `parsed` reads the lambda parameter `src`.
pub fn json_check(text: &str, parsed: &str) -> String {
    format!(
        r#"list_transform([{text}], lambda src: CASE
                    WHEN src IS NULL OR regexp_full_match(src, '\s*') THEN NULL
                    WHEN regexp_full_match(src, '\s*\[(\s*-?[0-9]+\s*,)+\s*\]\s*') THEN NULL
                    WHEN regexp_full_match(src, '\s*\{{\s*"[^"\\]*"\s*:\s*\}}\s*') THEN TRUE
                    WHEN {parsed} IS NULL THEN TRUE END)[1]"#
    )
}
