//! `COLUMNS(...)` and `UNPACK(COLUMNS(...))` in a select list, expanded when converted to the columns they match, as DuckDB expands them when it binds the query.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, refused, understood,
};
use crate::duckdb::conversion::constants::{COLUMNS_KIND, STRING_LITERAL_TYPE};

/// Whether `node` holds a `COLUMNS` expression.
pub(crate) fn holds_columns(node: &Value) -> bool {
    match node {
        Value::Object(map) => {
            node_kind(node).is_some_and(|(kind, _)| kind == COLUMNS_KIND)
                || map.values().any(holds_columns)
        }
        Value::Array(items) => items.iter().any(holds_columns),
        _ => false,
    }
}

/// Whether `node` holds a `COLUMNS` expression inside a query of its own, which reads that query's columns rather than the select list's.
fn nested_columns(node: &Value) -> bool {
    match node {
        Value::Object(map) => match node_kind(node) {
            Some(("select", payload)) => holds_columns(payload),
            _ => map.values().any(nested_columns),
        },
        Value::Array(items) => items.iter().any(nested_columns),
        _ => false,
    }
}

/// The select list with each item reading `COLUMNS(selector)` repeated once per column `names` the selector matches, in column order and named after the column unless the item has an alias; and each `UNPACK(COLUMNS(selector))` among a function's arguments spread into one argument per column.
pub(crate) fn expanded(items: &[Value], names: &[String]) -> Result<Vec<Value>, Refusal> {
    let mut expanded: Vec<Value> = Vec::new();
    for item in items {
        if !holds_columns(item) {
            expanded.push(item.clone());
            continue;
        }
        if nested_columns(item) {
            return Err(refused(
                "columns",
                "COLUMNS inside a subquery of a select-list item reads the subquery's columns, which no rule expands".to_owned(),
            ));
        }
        let item = unpacked(item, names)?;
        let found = selectors(&item);
        let selector = match found.as_slice() {
            [] => {
                expanded.push(item);
                continue;
            }
            [selector] => field(understood(selector, "columns", &["this"])?, "this").clone(),
            _ => {
                return Err(refused(
                    "columns",
                    "the item reads COLUMNS more than once, whose columns DuckDB pairs".to_owned(),
                ));
            }
        };
        for name in matched(&selector, names)? {
            let read = replaced(&item, &json!({ "column": { "name": { "name": name } } }));
            expanded.push(match node_kind(&read) {
                Some(("alias", _)) => read,
                _ => json!({ "alias": { "this": read, "alias": { "name": name } } }),
            });
        }
    }
    Ok(expanded)
}

/// `node` with each `UNPACK(COLUMNS(...))` argument of a function spread into its columns.
fn unpacked(node: &Value, names: &[String]) -> Result<Value, Refusal> {
    Ok(match node {
        Value::Object(map) => {
            let mut next = serde_json::Map::new();
            for (key, value) in map {
                let value = match (key.as_str(), value) {
                    ("args", Value::Array(args)) => {
                        let mut spread: Vec<Value> = Vec::new();
                        for arg in args {
                            match node_kind(arg) {
                                Some(("columns", columns)) if !columns["unpack"].is_null() => {
                                    let columns =
                                        understood(columns, "columns", &["this", "unpack"])?;
                                    spread.extend(matched(field(columns, "this"), names)?.into_iter().map(
                                        |name| json!({ "column": { "name": { "name": name } } }),
                                    ));
                                }
                                _ => spread.push(unpacked(arg, names)?),
                            }
                        }
                        Value::Array(spread)
                    }
                    _ => unpacked(value, names)?,
                };
                next.insert(key.clone(), value);
            }
            Value::Object(next)
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| unpacked(item, names))
                .collect::<Result<_, Refusal>>()?,
        ),
        other => other.clone(),
    })
}

/// The `COLUMNS` nodes in `node`.
fn selectors(node: &Value) -> Vec<&Value> {
    match node {
        Value::Object(map) => match node_kind(node) {
            Some(("columns", payload)) => vec![payload],
            _ => map.values().flat_map(selectors).collect(),
        },
        Value::Array(items) => items.iter().flat_map(selectors).collect(),
        _ => Vec::new(),
    }
}

/// How many of `names` are `name`, ignoring case.
fn occurrences(names: &[String], name: &str) -> usize {
    names
        .iter()
        .filter(|other| other.eq_ignore_ascii_case(name))
        .count()
}

/// `node` with its one `COLUMNS` node replaced by `column`.
fn replaced(node: &Value, column: &Value) -> Value {
    match node {
        Value::Object(_) if node_kind(node).is_some_and(|(kind, _)| kind == COLUMNS_KIND) => {
            column.clone()
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| (key.clone(), replaced(value, column)))
                .collect(),
        ),
        Value::Array(items) => {
            Value::Array(items.iter().map(|item| replaced(item, column)).collect())
        }
        other => other.clone(),
    }
}

/// The columns of `names` a `COLUMNS` selector matches, in order: a regular expression of literal characters, `.`, `[...]` classes and the anchors `^` and `$`, matched anywhere in the name; a lambda `c LIKE 'pattern'`; or `*` with `EXCLUDE`. DuckDB rejects a selector matching no column.
fn matched(selector: &Value, names: &[String]) -> Result<Vec<String>, Refusal> {
    if names.iter().any(|name| !name.is_ascii()) {
        return Err(refused(
            "columns",
            "a column name holds characters beyond ASCII, which no rule matches a selector against"
                .to_owned(),
        ));
    }
    let keep: Box<dyn Fn(&str) -> bool> = match node_kind(selector) {
        Some(("literal", literal)) if literal["literal_type"] == STRING_LITERAL_TYPE => {
            let pattern = Pattern::parse(literal["value"].as_str().unwrap_or_default())?;
            Box::new(move |name| pattern.finds(name))
        }
        Some(("lambda", lambda)) => {
            let pattern = like_pattern(lambda)?;
            Box::new(move |name| like(name.as_bytes(), pattern.as_bytes()))
        }
        Some(("star", star)) => {
            let star = understood(star, "star", &["except"])?;
            let excluded = list(star, "except")
                .iter()
                .map(identifier)
                .collect::<Result<Vec<String>, Refusal>>()?;
            if let Some(name) = excluded
                .iter()
                .find(|excluded| occurrences(names, excluded) != 1)
            {
                return Err(refused(
                    "columns",
                    format!("EXCLUDE names no one column `{name}`"),
                ));
            }
            Box::new(move |name| {
                !excluded
                    .iter()
                    .any(|other| other.eq_ignore_ascii_case(name))
            })
        }
        _ => {
            return Err(refused(
                "columns",
                "no rule matches columns by this COLUMNS selector".to_owned(),
            ));
        }
    };
    let matched: Vec<String> = names.iter().filter(|name| keep(name)).cloned().collect();
    match matched.is_empty() {
        true => Err(refused(
            "columns",
            "COLUMNS matches no column, which DuckDB rejects".to_owned(),
        )),
        false => Ok(matched),
    }
}

/// The pattern of a lambda `lambda c: c LIKE 'pattern'`, without an escape character.
fn like_pattern(lambda: &Value) -> Result<String, Refusal> {
    let lambda = understood(
        lambda,
        "lambda",
        &["body", "colon", "parameter_types", "parameters"],
    )?;
    if field(lambda, "colon").as_bool() != Some(true) {
        return Err(refused(
            "columns",
            "DuckDB rejects the arrow lambda `c -> ...` as deprecated; it reads only `lambda c: ...`".to_owned(),
        ));
    }
    let parameter = match list(lambda, "parameters") {
        [parameter] => identifier(parameter)?,
        _ => String::new(),
    };
    let pattern = match node_kind(field(lambda, "body")) {
        Some(("like", like)) => {
            let like = understood(like, "like", &["left", "right"])?;
            match (
                node_kind(field(like, "left")),
                node_kind(field(like, "right")),
            ) {
                (Some(("column", column)), Some(("literal", literal)))
                    if identifier(field(understood(column, "column", &["name"])?, "name"))?
                        .eq_ignore_ascii_case(&parameter)
                        && literal["literal_type"] == STRING_LITERAL_TYPE =>
                {
                    literal["value"].as_str().map(str::to_owned)
                }
                _ => None,
            }
        }
        _ => None,
    };
    match pattern {
        Some(pattern) if !pattern.contains('\\') => Ok(pattern),
        _ => Err(refused(
            "columns",
            "no rule matches columns by a lambda other than `lambda c: c LIKE 'pattern'`"
                .to_owned(),
        )),
    }
}

/// Whether `text` matches the LIKE `pattern`, case and all: `%` any run of characters, `_` any one.
fn like(text: &[u8], pattern: &[u8]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some((b'%', rest)) => (0..=text.len()).any(|skip| like(&text[skip..], rest)),
        Some((&wanted, rest)) => text
            .split_first()
            .is_some_and(|(&found, tail)| (wanted == b'_' || wanted == found) && like(tail, rest)),
    }
}

/// A regular expression of fixed length: anchors, then one atom per character.
struct Pattern {
    start: bool,
    end: bool,
    atoms: Vec<Atom>,
}

/// One character of a [`Pattern`].
enum Atom {
    /// `.`, any character but a newline.
    Any,
    /// A literal character.
    Literal(u8),
    /// A `[...]` class: its single characters and inclusive ranges.
    Class(Vec<(u8, u8)>),
}

impl Atom {
    /// Whether the atom matches `byte`.
    fn accepts(&self, byte: u8) -> bool {
        match self {
            Atom::Any => byte != b'\n',
            Atom::Literal(wanted) => *wanted == byte,
            Atom::Class(ranges) => ranges
                .iter()
                .any(|(low, high)| (*low..=*high).contains(&byte)),
        }
    }
}

impl Pattern {
    /// The pattern `text` spells, refused unless it uses only the anchors, `.`, `[...]` classes without negation and literal characters.
    fn parse(text: &str) -> Result<Self, Refusal> {
        let refusal = || {
            refused(
                "columns",
                format!(
                    "no rule matches the regular expression `{text}`, which uses more than literal characters, `.`, `[...]` and the anchors `^` and `$`"
                ),
            )
        };
        let mut bytes = text.as_bytes();
        let start = bytes.first() == Some(&b'^');
        if start {
            bytes = &bytes[1..];
        }
        let end = bytes.last() == Some(&b'$');
        if end {
            bytes = &bytes[..bytes.len() - 1];
        }
        let mut atoms: Vec<Atom> = Vec::new();
        let mut rest = bytes;
        while let Some((&first, tail)) = rest.split_first() {
            rest = tail;
            atoms.push(match first {
                b'.' => Atom::Any,
                b'[' => {
                    let close = rest
                        .iter()
                        .position(|&byte| byte == b']')
                        .ok_or_else(refusal)?;
                    let (inside, after) = (&rest[..close], &rest[close + 1..]);
                    rest = after;
                    if inside.is_empty()
                        || inside.iter().any(|byte| {
                            !byte.is_ascii_alphanumeric() && *byte != b'-' && *byte != b'_'
                        })
                    {
                        return Err(refusal());
                    }
                    let mut ranges: Vec<(u8, u8)> = Vec::new();
                    let mut index = 0;
                    while index < inside.len() {
                        match inside.get(index + 1..index + 3) {
                            Some(&[b'-', high]) if high >= inside[index] => {
                                ranges.push((inside[index], high));
                                index += 3;
                            }
                            _ if inside[index] == b'-' => return Err(refusal()),
                            _ => {
                                ranges.push((inside[index], inside[index]));
                                index += 1;
                            }
                        }
                    }
                    Atom::Class(ranges)
                }
                byte if byte.is_ascii_alphanumeric() || byte == b'_' || byte == b' ' => {
                    Atom::Literal(byte)
                }
                _ => return Err(refusal()),
            });
        }
        Ok(Self { start, end, atoms })
    }

    /// Whether the pattern matches part of `name`, as DuckDB's `COLUMNS` matches a regular expression.
    fn finds(&self, name: &str) -> bool {
        let name = name.as_bytes();
        let length = self.atoms.len();
        let starts: Vec<usize> = match (self.start, self.end) {
            (true, _) => vec![0],
            (false, true) => name.len().checked_sub(length).into_iter().collect(),
            (false, false) => (0..=name.len().saturating_sub(length)).collect(),
        };
        starts.into_iter().any(|start| self.matches_at(name, start))
    }

    /// Whether the pattern matches `name` from byte `start`.
    fn matches_at(&self, name: &[u8], start: usize) -> bool {
        let length = self.atoms.len();
        name.len() >= start + length
            && (!self.end || name.len() == start + length)
            && self
                .atoms
                .iter()
                .zip(&name[start..])
                .all(|(atom, &byte)| atom.accepts(byte))
    }
}
