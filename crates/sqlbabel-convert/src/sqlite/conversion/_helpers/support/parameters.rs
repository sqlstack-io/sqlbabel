//! Bound parameters: SQLite's numbering of a statement's markers, each marker bound to a literal whose storage class it then has, written as DuckDB's `$n` or as the literal itself.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::sqlite::parse::main::parse::parse;
use sqlbabel_parse::sqlite::scan;
use sqlbabel_parse::sqlite::scan::models::{Token, TokenKind};

use crate::sqlite::conversion::_helpers::expressions::dispatch::expression;
use crate::sqlite::conversion::_helpers::support::scope::{Scope, Site};
use crate::sqlite::conversion::_helpers::support::tree::{list, node_kind, refused};
use crate::sqlite::conversion::_helpers::support::values::{literal_sql, single};
use crate::sqlite::conversion::constants::BOUND_PARAMETER_KIND;
use crate::sqlite::conversion::models::{Literal, StorageClass};

/// A parameter bound: its DuckDB number, the storage class of its value, and its literal where that is written in place of `$n`.
type Bound = (u32, StorageClass, Option<(String, Option<i64>)>);

/// The parameters SQLite numbers in a statement: each number with the markers that name it.
struct Numbering {
    /// Each parameter number, with its named markers and `?N` for its number.
    markers: BTreeMap<u32, BTreeSet<String>>,
    /// The number of the statement's one `?`, if it has one.
    anonymous: Option<u32>,
    /// The numbers a `?` or `?N` marker names, rather than only a name.
    positional: BTreeSet<u32>,
}

impl Numbering {
    /// The number of the parameter `marker` names, if the statement names it.
    fn number(&self, marker: &str) -> Option<u32> {
        self.markers
            .iter()
            .find(|(_, markers)| markers.contains(marker))
            .map(|(number, _)| *number)
    }

    /// Whether the statement names `marker`; where `strict`, `?N` names only a `?` or `?N` marker, not the name SQLite also numbers N.
    fn names(&self, marker: &str, strict: bool) -> bool {
        match self.number(marker) {
            Some(number) => {
                !(strict && marker.starts_with('?')) || self.positional.contains(&number)
            }
            None => false,
        }
    }
}

/// `node` with every marker rewritten as a bound parameter numbered for DuckDB, and the DuckDB literal of each `$n` in order; `inline` writes each literal in place of its `$n` and returns none, and binds a named marker by its name only. A marker bound to no value refuses, as does a binding naming no marker.
pub(crate) fn bind_parameters(
    node: Value,
    source: &str,
    (bindings, inline): (&[(String, String)], bool),
    log: &ProvenanceLog,
) -> Result<(Value, Vec<String>), Refusal> {
    let numbering = numbering(source)?;
    if let Some((marker, _)) = bindings
        .iter()
        .find(|(marker, _)| !numbering.names(marker, inline))
    {
        return Err(refused(
            "parameter",
            format!("a value is bound to {marker}, which the statement does not name"),
        ));
    }
    let mut numbers: BTreeMap<u32, Bound> = BTreeMap::new();
    let mut values: Vec<String> = Vec::new();
    for (number, markers) in &numbering.markers {
        let bound: Vec<&String> = bindings
            .iter()
            .filter(|(marker, _)| markers.contains(marker))
            .map(|(_, value)| value)
            .collect();
        let named = markers
            .iter()
            .find(|marker| !marker.starts_with('?'))
            .or_else(|| markers.iter().next())
            .map_or("?", String::as_str);
        let value = match bound.as_slice() {
            [value] => *value,
            [] => {
                return Err(refused(
                    "parameter",
                    format!(
                        "the parameter {named} has no bound value; pass --bind {named}=LITERAL (bindings= in Python)"
                    ),
                ));
            }
            _ => {
                return Err(refused(
                    "parameter",
                    format!("the parameter {named} is bound to more than one value"),
                ));
            }
        };
        let (class, sql, integer) = bound_value(value, log)?;
        values.push(sql.clone());
        numbers.insert(
            *number,
            (
                u32::try_from(values.len()).unwrap_or(u32::MAX),
                class,
                inline.then_some((sql, integer)),
            ),
        );
    }
    let node = rewrite(node, &numbering, &numbers)?;
    Ok((node, if inline { Vec::new() } else { values }))
}

/// Those of `bindings` whose marker the statement `source` names, for a script whose statements share them.
pub(crate) fn named_bindings(
    source: &str,
    bindings: &[(String, String)],
) -> Result<Vec<(String, String)>, Refusal> {
    let numbering = numbering(source)?;
    Ok(bindings
        .iter()
        .filter(|(marker, _)| numbering.names(marker, true))
        .cloned()
        .collect())
}

/// Whether the statement `source` holds a parameter marker.
pub(crate) fn has_markers(source: &str) -> bool {
    scan(source)
        .iter()
        .any(|token| token.kind == TokenKind::Variable)
}

/// SQLite's parameter numbers, assigned in token order: `?` takes the next number, `?N` the number N, and a name its first use's next number.
fn numbering(source: &str) -> Result<Numbering, Refusal> {
    let mut numbering = Numbering {
        markers: BTreeMap::new(),
        anonymous: None,
        positional: BTreeSet::new(),
    };
    let mut names: BTreeMap<String, u32> = BTreeMap::new();
    let mut last: u32 = 0;
    for token in scan(source) {
        if token.kind != TokenKind::Variable {
            continue;
        }
        let text = token.value.as_str();
        let number = match text.strip_prefix('?') {
            Some("") => {
                if numbering.anonymous.is_some() {
                    return Err(refused(
                        "placeholder",
                        "the statement has more than one `?`; number each parameter as ?N"
                            .to_owned(),
                    ));
                }
                last += 1;
                numbering.anonymous = Some(last);
                last
            }
            Some(digits) => {
                let number = digits.parse::<u32>().map_err(|_| {
                    refused("placeholder", format!("{text} is no parameter number"))
                })?;
                last = last.max(number);
                number
            }
            None => match names.get(text) {
                Some(number) => *number,
                None => {
                    last += 1;
                    names.insert(text.to_owned(), last);
                    numbering
                        .markers
                        .entry(last)
                        .or_default()
                        .insert(text.to_owned());
                    last
                }
            },
        };
        if text.starts_with('?') {
            numbering.positional.insert(number);
        }
        numbering
            .markers
            .entry(number)
            .or_default()
            .insert(format!("?{number}"));
    }
    Ok(numbering)
}

/// The storage class and the typed DuckDB literal of a bound value, which must be one literal or NULL, and an integer's value; a real and a blob literal are typed already, an integer and a text cast to BIGINT and VARCHAR.
fn bound_value(
    value: &str,
    log: &ProvenanceLog,
) -> Result<(StorageClass, String, Option<i64>), Refusal> {
    let not_literal = || {
        refused(
            "parameter",
            format!("the bound value {value} is no single literal"),
        )
    };
    if !literal(&scan(value)) {
        return Err(not_literal());
    }
    let parsed = parse(&format!("SELECT {value}")).map_err(|_| not_literal())?;
    let [statement] = parsed.statements.as_slice() else {
        return Err(not_literal());
    };
    if !parsed.gaps.is_empty() {
        return Err(not_literal());
    }
    let tree = serde_json::to_value(statement).map_err(|_| not_literal())?;
    let Some(("select", select)) = node_kind(&tree) else {
        return Err(not_literal());
    };
    let Some(select) = select.as_object() else {
        return Err(not_literal());
    };
    let [item] = list(select, "expressions") else {
        return Err(not_literal());
    };
    if !matches!(
        node_kind(item).map(|(kind, _)| kind),
        Some("literal" | "null" | "neg" | "pos")
    ) {
        return Err(not_literal());
    }
    let scope = Scope::default();
    let emitted = expression(item, Site { log, scope: &scope })?;
    if emitted.constant && emitted.values.as_deref() == Some(&[None]) {
        return Ok((StorageClass::Null, "NULL".to_owned(), None));
    }
    let literal = single(&emitted).ok_or_else(not_literal)?;
    let class = literal.class();
    let sql = literal_sql(literal);
    let integer = match literal {
        Literal::Integer(integer) => Some(*integer),
        _ => None,
    };
    Ok(match class {
        StorageClass::Integer | StorageClass::Text => (
            class,
            format!("CAST({sql} AS {})", class.duckdb_name()),
            integer,
        ),
        _ => (class, sql, integer),
    })
}

/// Whether `tokens` are one string, blob or number, a number optionally signed, or `NULL`.
fn literal(tokens: &[Token]) -> bool {
    match tokens {
        [sign, number] if matches!(sign.kind, TokenKind::Op("MINUS" | "PLUS")) => {
            matches!(number.kind, TokenKind::Number(_))
        }
        [token] => matches!(
            token.kind,
            TokenKind::String | TokenKind::Blob | TokenKind::Number(_) | TokenKind::Keyword("NULL")
        ),
        _ => false,
    }
}

/// `node` with each marker node under it replaced by its bound parameter, which carries its literal where that is written in place.
fn rewrite(
    node: Value,
    numbering: &Numbering,
    numbers: &BTreeMap<u32, Bound>,
) -> Result<Value, Refusal> {
    let marker = match node_kind(&node) {
        Some(("placeholder", payload)) => {
            Some(match payload.get("index").and_then(Value::as_u64) {
                Some(index) => Some(u32::try_from(index).map_err(|_| {
                    refused("placeholder", format!("?{index} is no parameter number"))
                })?),
                None => numbering.anonymous,
            })
        }
        Some(("parameter", payload)) => {
            let sigil = match payload.get("style").and_then(Value::as_str) {
                Some("Colon") => ":",
                Some("At") => "@",
                Some("Dollar") => "$",
                _ => {
                    return Err(refused(
                        "parameter",
                        "the marker style is not SQLite's".to_owned(),
                    ));
                }
            };
            let name = payload
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            Some(numbering.number(&format!("{sigil}{name}")))
        }
        _ => None,
    };
    if let Some(number) = marker {
        let Some((duckdb, class, inline)) = number.and_then(|number| numbers.get(&number)) else {
            return Err(refused(
                "parameter",
                "a marker in the tree is not one the statement's text numbers".to_owned(),
            ));
        };
        let (value, known) = match inline {
            Some((sql, integer)) => (Some(sql), *integer),
            None => (None, None),
        };
        return Ok(json!({
            BOUND_PARAMETER_KIND: { "number": duckdb, "class": class, "value": value, "known": known }
        }));
    }
    Ok(match node {
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| rewrite(item, numbering, numbers))
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, item)| Ok((key, rewrite(item, numbering, numbers)?)))
                .collect::<Result<_, Refusal>>()?,
        ),
        other => other,
    })
}
