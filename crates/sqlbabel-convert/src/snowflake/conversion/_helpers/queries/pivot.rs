//! PIVOT in FROM: each listed key's aggregate, grouped by the source's other columns.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_semantics::snowflake::typing::types::ColumnSpec;

use crate::snowflake::conversion::_helpers::support::tree::{
    LITERAL_STRING, Payload, field, identifier_name, integer_literal, list, node_construct,
    node_kind, payload_object, require_understood,
};
use crate::snowflake::conversion::constants::PIVOT_AGGREGATES;

/// `pivot` over a source of `columns` as a subquery grouping its other columns, one aggregate per key.
pub(crate) fn pivot_subquery(pivot: &Payload, columns: &[ColumnSpec]) -> Result<Value, Refusal> {
    let construct = node_construct("pivot");
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    require_understood(
        pivot,
        &[
            "this",
            "expressions",
            "fields",
            "alias",
            "alias_columns",
            "default_on_null",
        ],
        &construct,
    )?;
    let [aggregate] = list(pivot, "expressions") else {
        return Err(refuse("a PIVOT of other than one aggregate"));
    };
    let call = match node_kind(aggregate) {
        Some(("aggregate_function", call)) => payload_object(call, &construct)?,
        _ => return Err(refuse("expected a PIVOT aggregate")),
    };
    require_understood(call, &["name", "args"], &construct)?;
    let name = call.get("name").and_then(Value::as_str).unwrap_or_default();
    if !PIVOT_AGGREGATES.contains(&name.to_ascii_uppercase().as_str()) {
        return Err(refuse(
            "a PIVOT aggregate other than SUM, MAX, MIN or COUNT",
        ));
    }
    if let Some(default) = pivot.get("default_on_null").filter(|v| !v.is_null())
        && !(name.eq_ignore_ascii_case("count") && integer_literal(default) == Some(0))
    {
        return Err(refuse("only COUNT with DEFAULT ON NULL (0) is supported"));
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
    let numeric = columns.iter().any(|column| {
        column.name == key_name
            && matches!(column.data_type, SnowflakeType::Number { scale: 0, .. })
    });
    let mut seen: BTreeSet<String> = BTreeSet::new();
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
        let heading = literal_heading(literal, numeric)
            .ok_or_else(|| refuse("expected a text or whole-number PIVOT key"))?;
        seen.insert(heading.clone());
        literals.push(literal);
        headings.push(alias.unwrap_or(heading));
    }
    if keys.is_empty() || seen.len() != keys.len() {
        return Err(refuse("expected distinct PIVOT literals"));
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
        0 if literals
            .iter()
            .filter_map(|key| text_literal(key))
            .any(|text| text.contains(['\'', '\\'])) =>
        {
            return Err(refuse(
                "a PIVOT key holding a quote or backslash without an alias column list, whose \
                 column name no recording shows",
            ));
        }
        0 => groups
            .iter()
            .map(|group| group.name.clone())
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

/// Snowflake quotes text headings but uses the digits alone for whole numbers.
fn literal_heading(node: &Value, numeric: bool) -> Option<String> {
    if !numeric {
        return text_literal(node).map(|text| format!("'{text}'"));
    }
    let digits = integer_literal(node)?.to_string();
    (node["literal"]["value"] == digits).then_some(digits)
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
