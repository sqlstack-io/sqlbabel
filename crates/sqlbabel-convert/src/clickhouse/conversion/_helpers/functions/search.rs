//! Byte searches and a shared RE2 subset with a nonempty match and no replacement escapes.

use crate::clickhouse::conversion::_helpers::expressions::literals::{
    predicate, quoted_text, raise,
};
use crate::clickhouse::conversion::constants::UNREAD_TEXT_ERROR;
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted, Literal};

/// Restrict byte offsets and case mappings to text where DuckDB agrees character for character.
pub(super) fn ascii_text(x: &str) -> String {
    let error = raise(UNREAD_TEXT_ERROR, ClickHouseType::String);
    format!("CASE WHEN octet_length(encode({x})) <> length({x}) THEN {error} ELSE {x} END")
}

/// DuckDB returns a character offset. Measure the bytes preceding its match.
pub(crate) fn byte_position(x: &str, y: &str) -> String {
    format!(
        "CASE WHEN instr({x}, {y}) = 0 THEN 0 ELSE octet_length(encode(left({x}, instr({x}, {y}) - 1))) + 1 END"
    )
}

/// ClickHouse's non-UTF8 searches fold ASCII letters only.
fn folded(sql: &str) -> String {
    format!("translate({sql}, 'ABCDEFGHIJKLMNOPQRSTUVWXYZ', 'abcdefghijklmnopqrstuvwxyz')")
}

/// A literal sequence of letters or digits, with optional greedy repetition of individual characters.
fn simple_pattern(pattern: &str) -> bool {
    let mut letter = false;
    for c in pattern.chars() {
        if c.is_ascii_alphanumeric() {
            letter = true;
        } else if c == '+' && letter {
            letter = false;
        } else {
            return false;
        }
    }
    !pattern.is_empty()
}

/// Search with a constant expression; keep unsupported patterns and replacement references refused.
pub(crate) fn search(
    name: &str,
    value: &Emitted,
    pattern: &Emitted,
    replacement: Option<&Emitted>,
) -> Option<Emitted> {
    let Some(Literal::Text(s)) = &pattern.literal else {
        return None;
    };
    if pattern.nullable || replacement.is_some_and(|arg| arg.nullable) {
        return None;
    }
    let (x, y) = (&value.sql, &pattern.sql);
    let nullable = value.nullable;
    let string = |sql| Emitted::typed(sql, ClickHouseType::String, nullable);
    let count = |sql: String| {
        Emitted::typed(
            format!("CAST(({sql}) AS UBIGINT)"),
            ClickHouseType::integer(false, 64),
            nullable,
        )
    };
    if let Some(z) = replacement {
        if !simple_pattern(s) || !matches!(&z.literal,Some(Literal::Text(t)) if !t.contains('\\')) {
            return None;
        }
        let flag = match name {
            "replaceRegexpAll" | "REGEXP_REPLACE" => ", 'g'",
            "replaceRegexpOne" => "",
            _ => return None,
        };
        return Some(string(format!("regexp_replace({x}, {y}, {}{flag})", z.sql)));
    }
    // For a single character, ClickHouse can read the next row's first character on empty input.
    if matches!(
        name,
        "hasSubsequenceUTF8" | "hasSubsequenceCaseInsensitiveUTF8"
    ) && s.len() == 1
    {
        return None;
    }
    // Only ASCII guarantees identical case mappings and byte and character offsets.
    let guarded;
    let (name, x) = match name {
        "startsWithCaseInsensitiveUTF8"
        | "endsWithCaseInsensitiveUTF8"
        | "positionCaseInsensitiveUTF8"
        | "countSubstringsCaseInsensitiveUTF8"
        | "hasSubsequenceCaseInsensitiveUTF8"
        | "ilike"
        | "notILike"
            if s.is_ascii() =>
        {
            guarded = ascii_text(x);
            (name.trim_end_matches("UTF8"), &guarded)
        }
        _ => (name, x),
    };
    let word = !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric());
    Some(match name {
        "ilike" | "notILike" if s.is_ascii() && !s.contains('\\') => {
            let op = if name == "ilike" { "LIKE" } else { "NOT LIKE" };
            predicate(format!("({} {op} {})", folded(x), folded(y)), nullable)
        }
        "like" if !s.contains('\\') => predicate(format!("({x} LIKE {y})"), nullable),
        "notLike" if !s.contains('\\') => predicate(format!("({x} NOT LIKE {y})"), nullable),
        "startsWithCaseInsensitive" if s.is_ascii() => predicate(
            format!("starts_with({}, {})", folded(x), folded(y)),
            nullable,
        ),
        "endsWithCaseInsensitive" if s.is_ascii() => {
            predicate(format!("ends_with({}, {})", folded(x), folded(y)), nullable)
        }
        "positionCaseInsensitive" | "instr" if s.is_ascii() => {
            count(byte_position(&folded(x), &folded(y)))
        }
        "countSubstringsCaseInsensitive" | "countMatchesCaseInsensitive" if word => count(format!(
            "len(string_split({}, {})) - 1",
            folded(x),
            folded(y)
        )),
        "hasSubsequence" | "hasSubsequenceUTF8" | "hasSubsequenceCaseInsensitive" if word => {
            let parts: Vec<_> = s.chars().map(|c| c.to_string()).collect();
            let pattern = parts.join(".*");
            let (input, pattern) = if name == "hasSubsequenceCaseInsensitive" {
                (folded(x), pattern.to_ascii_lowercase())
            } else {
                (x.clone(), pattern)
            };
            predicate(
                format!("regexp_matches({input}, {}, 's')", quoted_text(&pattern)),
                nullable,
            )
        }
        "hasToken" | "hasTokenOrNull" if word => {
            let sep = r"[\x00-\x2f\x3a-\x40\x5b-\x60\x7b-\x7f]";
            let pattern = quoted_text(&format!("(^|{sep}){s}($|{sep})"));
            predicate(
                format!("regexp_matches({x}, {pattern})"),
                nullable || matches!(name, "hasTokenOrNull"),
            )
        }
        "match" | "REGEXP_MATCHES" if simple_pattern(s) => {
            predicate(format!("regexp_matches({x}, {y})"), nullable)
        }
        "countMatches" if simple_pattern(s) => count(format!("len(regexp_extract_all({x}, {y}))")),
        "countMatchesCaseInsensitive" if simple_pattern(s) => {
            count(format!("len(regexp_extract_all({x}, {y}, 0, 'i'))"))
        }
        "extract" if simple_pattern(s) => string(format!("regexp_extract({x}, {y}, 0)")),
        "regexpExtract" | "REGEXP_EXTRACT"
            if simple_pattern(s.strip_prefix('(')?.strip_suffix(')')?) =>
        {
            string(format!("regexp_extract({x}, {y}, 1)"))
        }
        _ => return None,
    })
}
