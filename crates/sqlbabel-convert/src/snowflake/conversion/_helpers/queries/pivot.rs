//! PIVOT in FROM: each listed key's aggregate, grouped by the source's other columns.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::types::ColumnSpec;

use crate::snowflake::conversion::_helpers::queries::query::OUTPUT_NAME_MAX_CHARS;
use crate::snowflake::conversion::_helpers::support::tree::{
    LITERAL_STRING, Payload, field, identifier_name, list, node_construct, node_kind,
    payload_object, require_understood,
};
use crate::snowflake::conversion::constants::PIVOT_AGGREGATES;

/// Only automatic grouping labels keep delimiters. These quotes are data, not SQL escapes.
fn grouping_label(name: &str) -> String {
    let mut bytes = name.bytes();
    if bytes
        .next()
        .is_some_and(|b| b.is_ascii_uppercase() || b == b'_')
        && bytes.all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || matches!(b, b'_' | b'$'))
    {
        name.to_owned()
    } else {
        format!("\"{name}\"")
    }
}

/// `pivot` over a source of `columns` as a subquery grouping its other columns, one aggregate per key.
pub(crate) fn pivot_subquery(pivot: &Payload, columns: &[ColumnSpec]) -> Result<Value, Refusal> {
    let construct = node_construct("pivot");
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    require_understood(
        pivot,
        &["this", "expressions", "fields", "alias", "alias_columns"],
        &construct,
    )?;
    let [aggregate] = list(pivot, "expressions") else {
        return Err(refuse("a PIVOT of other than one aggregate"));
    };
    let call = match node_kind(aggregate) {
        Some(("aggregate_function", call)) => payload_object(call, &construct)?,
        _ => return Err(refuse("a PIVOT aggregate other than SUM or MAX")),
    };
    require_understood(call, &["name", "args"], &construct)?;
    let name = call.get("name").and_then(Value::as_str).unwrap_or_default();
    if !PIVOT_AGGREGATES.contains(&name.to_ascii_uppercase().as_str()) {
        return Err(refuse("a PIVOT aggregate other than SUM or MAX"));
    }
    let [measured] = list(call, "args") else {
        return Err(refuse("a PIVOT aggregate of other than one column"));
    };
    let measured_name = unqualified_column(measured)
        .ok_or_else(|| refuse("a PIVOT aggregate of other than an unqualified column"))?;
    let [spread] = list(pivot, "fields") else {
        return Err(refuse("a PIVOT with other than one FOR ... IN"));
    };
    let spread = match node_kind(spread) {
        Some(("in", spread)) => payload_object(spread, &construct)?,
        _ => return Err(refuse("a PIVOT FOR other than a column IN a list")),
    };
    require_understood(spread, &["this", "expressions"], &construct)?;
    let key = field(spread, "this", &construct)?;
    let key_name = unqualified_column(key)
        .ok_or_else(|| refuse("a PIVOT FOR other than an unqualified column"))?;
    let keys = list(spread, "expressions");
    let mut literals = Vec::with_capacity(keys.len());
    let mut headings = Vec::with_capacity(keys.len());
    for key in keys {
        let (literal, alias) = if let Some(alias) = key.get("pivot_alias") {
            let fields = payload_object(alias, &construct)?;
            require_understood(fields, &["this", "alias", "alias_explicit_as"], &construct)?;
            let heading = unqualified_column(&alias["alias"])
                .ok_or_else(|| refuse("expected a simple PIVOT key alias"))?;
            (&alias["this"], Some(heading))
        } else {
            (key, None)
        };
        let text = text_literal(literal).ok_or_else(|| refuse("expected a PIVOT text literal"))?;
        literals.push(literal);
        headings.push(alias.unwrap_or_else(|| format!("'{}'", text.replace('\'', "''"))));
    }
    let texts: BTreeSet<&str> = literals
        .iter()
        .filter_map(|literal| text_literal(literal))
        .collect();
    if keys.is_empty() || texts.len() != keys.len() {
        return Err(refuse(
            "a PIVOT IN list of other than distinct text literals",
        ));
    }
    let groups: Vec<&ColumnSpec> = columns
        .iter()
        .filter(|column| column.name != key_name && column.name != measured_name)
        .collect();
    if groups.len() + 2 != columns.len() {
        return Err(refuse(
            "a PIVOT whose FOR or aggregated column is not a distinct column of its source",
        ));
    }
    if groups.is_empty() {
        return Err(refuse("a PIVOT without a column to group by"));
    }
    let listed = list(pivot, "alias_columns");
    let names: Vec<Value> = match listed.len() {
        0 if texts.iter().any(|text| text.contains('\\')) => {
            return Err(refuse(
                "a PIVOT key containing a backslash without an alias column list",
            ));
        }
        0 => groups
            .iter()
            .map(|group| grouping_label(&group.name))
            .chain(headings)
            .map(|name| json!({ "name": name, "quoted": true }))
            .collect(),
        count if count == groups.len() + keys.len() => listed.to_vec(),
        _ => {
            return Err(refuse(
                "a PIVOT alias column list that does not name each of its columns",
            ));
        }
    };
    for identifier in &names {
        let name = identifier_name(identifier).unwrap_or_default();
        if name.is_empty()
            || name.contains('\\')
            || name.chars().any(char::is_control)
            || name.chars().count() > OUTPUT_NAME_MAX_CHARS
        {
            return Err(refuse(
                "unverified PIVOT output label; use a complete list of short column aliases",
            ));
        }
    }
    let mut expressions: Vec<Value> = Vec::with_capacity(names.len());
    let mut grouping: Vec<Value> = Vec::with_capacity(groups.len());
    for (group, name) in groups.iter().zip(&names) {
        let column = json!({ "column": { "name": { "name": group.name, "quoted": true } } });
        expressions.push(json!({ "alias": { "this": column, "alias": name } }));
        grouping.push(column);
    }
    for (literal, name) in literals.iter().zip(&names[groups.len()..]) {
        let case = json!({ "case": { "whens": [[{ "eq": { "left": key, "right": literal } }, measured]] } });
        let mut keyed = call.clone();
        keyed.insert("args".to_owned(), json!([case]));
        expressions
            .push(json!({ "alias": { "this": { "aggregate_function": keyed }, "alias": name } }));
    }
    let source = field(pivot, "this", &construct)?;
    let select = json!({ "select": {
        "expressions": expressions,
        "from": { "expressions": [source] },
        "group_by": { "expressions": grouping },
    } });
    let mut subquery = Map::from_iter([("this".to_owned(), select)]);
    if let Some(alias) = pivot.get("alias").filter(|alias| !alias.is_null()) {
        subquery.insert("alias".to_owned(), alias.clone());
    }
    Ok(Value::Object(subquery))
}

/// The name of a column node without a table.
fn unqualified_column(node: &Value) -> Option<String> {
    let ("column", column) = node_kind(node)? else {
        return None;
    };
    if column.get("table").is_some_and(|table| !table.is_null()) {
        return None;
    }
    identifier_name(column.get("name")?)
}

/// The text of a string literal node.
fn text_literal(node: &Value) -> Option<&str> {
    let ("literal", literal) = node_kind(node)? else {
        return None;
    };
    match literal.get("literal_type")?.as_str()? {
        LITERAL_STRING => literal.get("value")?.as_str(),
        _ => None,
    }
}
