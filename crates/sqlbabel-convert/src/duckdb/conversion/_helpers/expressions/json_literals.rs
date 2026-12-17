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

/// Validate before tokenizing, keeping duplicate keys in their original order.
pub(crate) fn document(text: &str) -> Option<Node> {
    if text.contains('\\') || serde_json::from_str::<serde_json::Value>(text).is_err() {
        return None;
    }
    let (root, _) = node(&tokens(text), 0)?;
    Some(root)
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

/// The tokens of standard JSON text without escapes: strings, numbers, words and punctuation.
fn tokens(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        let mut token = String::from(character);
        match character {
            '"' => {
                for next in characters.by_ref() {
                    token.push(next);
                    if next == '"' {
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
