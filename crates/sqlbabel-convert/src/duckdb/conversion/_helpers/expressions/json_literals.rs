//! JSON literals read when the query converts: the value DuckDB reads at a path of a literal document, written as DuckDB writes it, so the converted SQL holds the answer and no rewrite of its numbers.

use crate::duckdb::conversion::_helpers::expressions::json::Read;
use crate::duckdb::conversion::_helpers::expressions::json_numbers::printed_number;
use crate::duckdb::conversion::constants::JSON_NULL;

/// A JSON value with each scalar kept as its token's text.
pub(crate) enum Node {
    Scalar(String),
    Array(Vec<Node>),
    Object(Vec<(String, Node)>),
}

/// Keep duplicate keys in their original order and accept DuckDB's trailing commas.
pub(crate) fn document(text: &str) -> Option<Node> {
    let mut parts = tokens(text);
    if serde_json::from_str::<serde_json::Value>(text).is_err() {
        if text.contains('\\')
            || text
                .chars()
                .any(|c| c.is_whitespace() && !matches!(c, ' ' | '\r' | '\n' | '\t'))
        {
            return None;
        }
        let mut clean: Vec<String> = Vec::new();
        for part in parts {
            if matches!(part.as_str(), "]" | "}")
                && matches!(clean.last().map(String::as_str), Some(","))
                && let [.., previous, _] = clean.as_slice()
                && !matches!(previous.as_str(), "[" | "{")
            {
                clean.pop();
            }
            clean.push(part);
        }
        if serde_json::from_str::<serde_json::Value>(&clean.join(" ")).is_err() {
            return None;
        }
        parts = clean;
    }
    for token in &mut parts {
        if token.starts_with('"') && token.contains('\\') {
            let Ok(decoded) = serde_json::from_str::<String>(token) else {
                return None;
            };
            *token = quoted(&decoded);
        }
    }
    let (root, _) = node(&parts, 0)?;
    Some(root)
}

/// DuckDB uses uppercase hex digits for JSON control characters.
pub(crate) fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '"' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            '\0'..='\u{1f}' => out.push_str(&format!("\\u{:04X}", ch as u32)),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// What DuckDB's read returns for the standard JSON literal `document` at the BigQuery path `path`, `Some(None)` for NULL; `None` where the literal holds an escape, or the read is a string or boolean as JSON, which the converted SQL reads instead.
pub(crate) fn folded(document: &str, path: &str, read: Read) -> Option<Option<String>> {
    if document.contains('\\') {
        return None;
    }
    let (root, _) = node(&tokens(document), 0)?;
    let Some(at) = located(&root, path)? else {
        return Some(None);
    };
    match (read, at) {
        (Read::Json, Node::Scalar(token)) if token.starts_with(['"', 't', 'f']) => None,
        (Read::Text | Read::Scalar, Node::Scalar(token)) if token == JSON_NULL => Some(None),
        (Read::Text, Node::Scalar(token)) if token.starts_with('"') => {
            Some(Some(token[1..token.len() - 1].to_owned()))
        }
        (Read::Scalar, Node::Array(_) | Node::Object(_)) => Some(None),
        (_, at) => written(at).map(Some),
    }
}

/// The tokens of JSON text: strings, numbers, words and punctuation.
pub(crate) fn tokens(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        let mut token = String::from(character);
        match character {
            '"' => {
                while let Some(next) = characters.next() {
                    token.push(next);
                    if next == '\\' {
                        if let Some(escaped) = characters.next() {
                            token.push(escaped);
                        }
                    } else if next == '"' {
                        break;
                    }
                }
            }
            '-' | '0'..='9' => {
                while let Some(next) =
                    characters.next_if(|c| c.is_ascii_digit() || ".eE+-".contains(*c))
                {
                    token.push(next);
                }
            }
            'a'..='z' => {
                while let Some(next) = characters.next_if(char::is_ascii_lowercase) {
                    token.push(next);
                }
            }
            _ if character.is_whitespace() => continue,
            _ => {}
        }
        found.push(token);
    }
    found
}

/// The value starting at token `at`, and the token after it.
fn node(tokens: &[String], at: usize) -> Option<(Node, usize)> {
    let token = tokens.get(at)?;
    let (close, keyed) = match token.as_str() {
        "[" => ("]", false),
        "{" => ("}", true),
        _ => return Some((Node::Scalar(token.clone()), at + 1)),
    };
    let (mut items, mut members): (Vec<Node>, Vec<(String, Node)>) = (Vec::new(), Vec::new());
    let mut at = at + 1;
    if tokens.get(at)?.as_str() != close {
        loop {
            at = match keyed {
                true => {
                    let key = tokens.get(at)?;
                    tokens.get(at + 1).filter(|colon| colon.starts_with(':'))?;
                    let (value, next) = node(tokens, at + 2)?;
                    members.push((key[1..key.len() - 1].to_owned(), value));
                    next
                }
                false => {
                    let (value, next) = node(tokens, at)?;
                    items.push(value);
                    next
                }
            };
            let separator = tokens.get(at)?.as_str();
            if separator == close {
                break;
            }
            separator.starts_with(',').then_some(())?;
            at += 1;
        }
    }
    let value = match keyed {
        true => Node::Object(members),
        false => Node::Array(items),
    };
    Some((value, at + 1))
}

/// The value at the BigQuery path `path`, `$` then `.key`, `."key"` and `[index]` steps, taking an object's first member of a key as DuckDB does; `Some(None)` where nothing is there.
pub(crate) fn located<'a>(root: &'a Node, path: &str) -> Option<Option<&'a Node>> {
    let mut rest = path.strip_prefix('$')?;
    let mut at = root;
    while !rest.is_empty() {
        let (key, index, after) = if let Some(after) = rest.strip_prefix(".\"") {
            let end = after.find('"')?;
            (Some(&after[..end]), None, &after[end + 1..])
        } else if let Some(after) = rest.strip_prefix('.') {
            let end = after.find(['.', '[']).unwrap_or(after.len());
            (Some(&after[..end]), None, &after[end..])
        } else {
            let after = rest.strip_prefix('[')?;
            let end = after.find(']')?;
            let Ok(index) = after[..end].parse::<usize>() else {
                return None;
            };
            (None, Some(index), &after[end + 1..])
        };
        let next = match (at, key, index) {
            (Node::Object(members), Some(key), _) => members
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            (Node::Array(items), _, Some(index)) => items.get(index),
            _ => None,
        };
        let Some(next) = next else {
            return Some(None);
        };
        at = next;
        rest = after;
    }
    Some(Some(at))
}

/// The value as DuckDB writes it: minified, each number as DuckDB prints it.
pub(crate) fn written(node: &Node) -> Option<String> {
    Some(match node {
        Node::Scalar(token)
            if token.starts_with(['-', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9']) =>
        {
            printed_number(token)?
        }
        Node::Scalar(token) => token.clone(),
        Node::Array(items) => format!(
            "[{}]",
            items
                .iter()
                .map(written)
                .collect::<Option<Vec<_>>>()?
                .join(",")
        ),
        Node::Object(members) => format!(
            "{{{}}}",
            members
                .iter()
                .map(|(key, value)| Some(format!("\"{key}\":{}", written(value)?)))
                .collect::<Option<Vec<_>>>()?
                .join(",")
        ),
    })
}
