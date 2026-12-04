//! The sequence an effect script's last nextval advanced, and `lastval()` read as `currval` of it.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::{Catalog, LastSequence, object_name};
use crate::postgres::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, refused,
};

/// What statement `node` leaves as the session's last nextval: `Undefined` where it advances no sequence, `Known` where it advances one exactly once per row it writes, and `Unknown` where a nextval may run zero times, runs inside a routine or a prepared statement, or advances more than one sequence.
pub(crate) fn advanced(node: &Value, catalog: &Catalog) -> LastSequence {
    let calls: Vec<Option<String>> = nextval_calls(node);
    let (mut sequences, certain): (Vec<String>, usize) =
        match node_kind(node).map(|(kind, payload)| (kind, payload.as_object())) {
            Some((_, None)) => return LastSequence::Unknown,
            Some(("insert", Some(insert))) => match serial_defaults(insert, catalog) {
                Some(defaults) => (defaults, cell_calls(insert)),
                None => return LastSequence::Unknown,
            },
            Some(("update" | "merge", Some(payload))) if writes_serials(payload, catalog) => {
                return LastSequence::Unknown;
            }
            Some(("execute", _)) => return LastSequence::Unknown,
            _ => (Vec::new(), 0),
        };
    if advances_unseen(node, catalog) || calls.len() != certain || calls.iter().any(Option::is_none)
    {
        return LastSequence::Unknown;
    }
    sequences.extend(calls.into_iter().flatten());
    sequences.sort();
    sequences.dedup();
    match sequences.as_slice() {
        [] => LastSequence::Undefined,
        [sequence] => LastSequence::Known(sequence.clone()),
        _ => LastSequence::Unknown,
    }
}

/// Whether `node` may advance a sequence it does not show: it calls a routine of the script, or reads a view whose query may advance one.
pub(crate) fn advances_unseen(node: &Value, catalog: &Catalog) -> bool {
    catalog
        .routines
        .iter()
        .any(|routine| calls_function(node, &routine.name))
        || catalog
            .relations
            .iter()
            .any(|relation| relation.advancing && reads(node, &relation.name))
}

/// Whether a view's `query` may advance a sequence when read.
pub(crate) fn advancing_view(query: &Value, catalog: &Catalog) -> bool {
    !nextval_calls(query).is_empty() || advances_unseen(query, catalog)
}

/// Whether `node` names a table called like relation `name` anywhere within it, by its name without schema, so in doubt it does.
pub(crate) fn reads(node: &Value, name: &str) -> bool {
    let short = name.rsplit('.').next().unwrap_or(name);
    match node {
        Value::Object(fields) => {
            fields
                .get("table")
                .and_then(|table| table.get("name"))
                .is_some_and(|read| identifier(read).is_ok_and(|read| read == short))
                || fields.values().any(|child| reads(child, name))
        }
        Value::Array(items) => items.iter().any(|item| reads(item, name)),
        _ => false,
    }
}

/// `node` with each `lastval()` as `currval` of the sequence the script's last nextval advanced; refused where no statement before it shows that sequence, where it advances one itself, or where it runs later than the statement, in a definition or a prepared statement.
pub(crate) fn read_lastval(
    node: &Value,
    catalog: &Catalog,
    advancing: &LastSequence,
) -> Result<Value, Refusal> {
    let refusal = |why: &str| Err(refused("lastval", format!("lastval {why}")));
    if !matches!(
        node_kind(node),
        Some(("insert" | "update" | "delete" | "merge" | "select", _))
    ) {
        return refusal("in a definition or prepared statement runs later than the statement");
    }
    if *advancing != LastSequence::Undefined {
        return refusal(
            "in a statement that itself advances a sequence depends on the order rows are written",
        );
    }
    match &catalog.last_sequence {
        LastSequence::Known(sequence) => Ok(replaced(node, sequence)),
        LastSequence::Undefined => {
            refusal("before any nextval raises an error PostgreSQL and DuckDB word differently")
        }
        LastSequence::Unknown => refusal(
            "reads a sequence the script does not show: an earlier nextval may have run zero times or advanced more than one",
        ),
    }
}

/// `node` with every `lastval()` call as `currval('sequence')`.
fn replaced(node: &Value, sequence: &str) -> Value {
    match node {
        Value::Object(fields) => {
            if let Some(function) = fields.get("function").and_then(Value::as_object)
                && named(function, "lastval")
            {
                let mut function = function.clone();
                function.insert("name".to_owned(), json!("currval"));
                function.insert(
                    "args".to_owned(),
                    json!([{ "literal": { "literal_type": "string", "value": sequence } }]),
                );
                return json!({ "function": function });
            }
            Value::Object(
                fields
                    .iter()
                    .map(|(key, child)| match key.as_str() {
                        "select" => (key.clone(), replaced(&named_lastvals(child), sequence)),
                        _ => (key.clone(), replaced(child, sequence)),
                    })
                    .collect(),
            )
        }
        Value::Array(items) => {
            Value::Array(items.iter().map(|item| replaced(item, sequence)).collect())
        }
        other => other.clone(),
    }
}

/// Each nextval call in `node`, outermost first: the sequence a plain lower-case literal names, `None` for any other argument.
fn nextval_calls(node: &Value) -> Vec<Option<String>> {
    match node {
        Value::Object(fields) => {
            let own = fields
                .get("function")
                .and_then(Value::as_object)
                .filter(|function| named(function, "nextval"))
                .map(|function| {
                    match function
                        .get("args")
                        .and_then(Value::as_array)
                        .map(Vec::as_slice)
                    {
                        Some([argument]) => plain_literal(argument),
                        _ => None,
                    }
                });
            own.into_iter()
                .chain(fields.values().flat_map(nextval_calls))
                .collect()
        }
        Value::Array(items) => items.iter().flat_map(nextval_calls).collect(),
        _ => Vec::new(),
    }
}

/// Whether `node` calls the function `name` anywhere within it.
fn calls_function(node: &Value, name: &str) -> bool {
    match node {
        Value::Object(fields) => {
            fields
                .get("function")
                .and_then(Value::as_object)
                .is_some_and(|function| named(function, name))
                || fields.values().any(|child| calls_function(child, name))
        }
        Value::Array(items) => items.iter().any(|item| calls_function(item, name)),
        _ => false,
    }
}

/// Whether a function node calls `name`, unquoted and unqualified.
fn named(function: &serde_json::Map<String, Value>, name: &str) -> bool {
    function
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|called| called.eq_ignore_ascii_case(name))
        && function.get("quoted").and_then(Value::as_bool) != Some(true)
}

/// The text of a string literal naming a sequence as written: a lower-case identifier, which `regclass` does not fold.
fn plain_literal(node: &Value) -> Option<String> {
    let text = node.get("literal")?.get("value")?.as_str()?;
    let mut characters = text.chars();
    let plain = characters
        .next()
        .is_some_and(|first| first.is_ascii_lowercase() || first == '_')
        && characters.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        });
    plain.then(|| text.to_owned())
}

/// How many VALUES cells of an INSERT are a whole nextval call, each run once per row.
fn cell_calls(insert: &Payload) -> usize {
    list(insert, "values")
        .iter()
        .flat_map(|row| row.as_array().map_or(&[][..], Vec::as_slice))
        .filter(|cell| {
            cell.get("function")
                .and_then(Value::as_object)
                .is_some_and(|function| named(function, "nextval"))
        })
        .count()
}

/// The sequences of the serial columns an INSERT fills with their defaults: those its column list leaves out of a VALUES list, or all of them for DEFAULT VALUES; `None` where a query supplies the rows, which may be none, or where the list names or leaves unnamed a serial column, which DEFAULT may fill.
fn serial_defaults(insert: &Payload, catalog: &Catalog) -> Option<Vec<String>> {
    let Ok(table) = object_name(field(insert, "table")) else {
        return None;
    };
    let Ok(relation) = catalog.relation(&table) else {
        return None;
    };
    if relation.serials.is_empty() {
        return Some(Vec::new());
    }
    let sequence = |(_, sequence): &(String, String)| sequence.clone();
    if flag(insert, "default_values") {
        return Some(relation.serials.iter().map(sequence).collect());
    }
    let Ok(named) = list(insert, "columns")
        .iter()
        .map(identifier)
        .collect::<Result<Vec<String>, _>>()
    else {
        return None;
    };
    let by_values = !field(insert, "query").is_object() && !list(insert, "values").is_empty();
    match by_values
        && !named.is_empty()
        && relation
            .serials
            .iter()
            .all(|(serial, _)| !named.contains(serial))
    {
        true => Some(relation.serials.iter().map(sequence).collect()),
        false => None,
    }
}

/// Whether an UPDATE or MERGE writes a table with serial columns, which `DEFAULT` may advance.
fn writes_serials(payload: &Payload, catalog: &Catalog) -> bool {
    ["table", "this"].iter().any(|key| {
        let Ok(name) = object_name(field(payload, key)) else {
            return false;
        };
        match catalog.relation(&name) {
            Ok(relation) => !relation.serials.is_empty(),
            Err(_) => false,
        }
    })
}

/// A SELECT's payload with each unaliased `lastval()` it projects aliased `lastval`, the column name PostgreSQL gives it, which reading it as `currval` would change.
fn named_lastvals(select: &Value) -> Value {
    let Some(items) = select.get("expressions").and_then(Value::as_array) else {
        return select.clone();
    };
    let named: Vec<Value> = items
        .iter()
        .map(
            |item| match item.get("function").and_then(Value::as_object) {
                Some(function) if named(function, "lastval") => json!({
                    "alias": { "this": item, "alias": { "name": "lastval", "quoted": false } }
                }),
                _ => item.clone(),
            },
        )
        .collect();
    let mut select = select.clone();
    if let Some(fields) = select.as_object_mut() {
        fields.insert("expressions".to_owned(), Value::Array(named));
    }
    select
}
