//! Flatten a two-level constant list before it would need an array-of-arrays type.

use serde_json::Value;

use crate::duckdb::conversion::_helpers::support::tree::{field, identifier, list, understood};
use crate::duckdb::conversion::constants::FUNCTION_KIND;

/// Where a single projection consumes the only reference to a nested column, collapse its literal rows and keep the ordinary one-level query rules.
pub(crate) fn flattened(node: &Value) -> Option<Value> {
    let select = node.get("select")?;
    let [item] = select.get("expressions")?.as_array()?.as_slice() else {
        return None;
    };
    let call = item.get("alias")?.get("this")?.get(FUNCTION_KIND)?;
    let name = call.get("name")?.as_str()?.to_ascii_lowercase();
    let Ok(call) = understood(call, FUNCTION_KIND, &["name", "args", "set_quantifier"]) else {
        return None;
    };
    if !matches!(field(call, "set_quantifier").as_str(), None | Some("none")) {
        return None;
    }
    let (column, unnest) = match (name.as_str(), list(call, "args")) {
        ("flatten", [column]) => (column, false),
        ("unnest", [column, option]) if two_levels(option) => (column, true),
        _ => return None,
    };
    let column_name = bare_column(column)?;
    let Ok(select) = understood(
        select,
        "select",
        &["expressions", "from", "with", "order_by"],
    ) else {
        return None;
    };
    let [table] = field(select, "from")
        .get("expressions")?
        .as_array()?
        .as_slice()
    else {
        return None;
    };
    let Ok(table) = understood(table.get("table")?, "table", &["name"]) else {
        return None;
    };
    let Ok(with) = understood(field(select, "with"), "with", &["ctes"]) else {
        return None;
    };
    let [cte] = list(with, "ctes") else {
        return None;
    };
    let Ok(relation) = identifier(field(table, "name")) else {
        return None;
    };
    let Ok(source) = identifier(cte.get("alias")?) else {
        return None;
    };
    if !relation.eq_ignore_ascii_case(&source) {
        return None;
    }
    if let Some(order) = field(select, "order_by").as_object() {
        for key in list(order, "expressions") {
            if bare_column(key.get("this")?)?.eq_ignore_ascii_case(&column_name) {
                return None;
            }
        }
    }
    let mut query = node.clone();
    let rows = &mut query["select"]["with"]["ctes"][0]["this"];
    let mut first = &*rows;
    while let Some(union) = first.get("union") {
        first = union.get("left")?;
    }
    let index = first
        .get("select")?
        .get("expressions")?
        .as_array()?
        .iter()
        .position(|item| {
            identifier(&item["alias"]["alias"])
                .is_ok_and(|name| name.eq_ignore_ascii_case(&column_name))
        })?;
    *rows = flatten_rows(rows.take(), index)?;
    let projection = &mut query["select"]["expressions"][0]["alias"]["this"];
    if unnest {
        projection[FUNCTION_KIND]["args"]
            .as_array_mut()?
            .truncate(1);
    } else {
        *projection = column.clone();
    }
    Some(query)
}

fn bare_column(node: &Value) -> Option<String> {
    let Ok(column) = understood(node.get("column")?, "column", &["name"]) else {
        return None;
    };
    let Ok(name) = identifier(field(column, "name")) else {
        return None;
    };
    Some(name)
}

fn two_levels(option: &Value) -> bool {
    let Some(named) = option.get("named_argument") else {
        return false;
    };
    let Ok(name) = identifier(&named["name"]) else {
        return false;
    };
    let value = &named["value"];
    match name.to_ascii_lowercase().as_str() {
        "recursive" => value["boolean"]["value"] == true,
        "max_depth" => integer(value) == Some(2),
        _ => false,
    }
}

fn integer(value: &Value) -> Option<i32> {
    let literal = value.get("literal")?;
    if !matches!(literal["literal_type"].as_str(), Some("number")) {
        return None;
    }
    let Ok(number) = literal["value"].as_str()?.parse::<i32>() else {
        return None;
    };
    Some(number)
}

/// Keep the explicit scalar type even for empty inner lists. Only integer literals avoid changing coercions between levels.
fn flatten_rows(mut row: Value, index: usize) -> Option<Value> {
    if let Some(union) = row.get_mut("union") {
        for key in ["left", "right"] {
            let branch = union.get_mut(key)?;
            *branch = flatten_rows(branch.take(), index)?;
        }
        return Some(row);
    }
    let item = row
        .get_mut("select")?
        .get_mut("expressions")?
        .get_mut(index)?;
    let cell = if item.get("alias").is_some() {
        &mut item["alias"]["this"]
    } else {
        item
    };
    let cast = cell.get_mut("cast")?;
    let inner = &cast["to"]["element_type"];
    if !matches!(
        (
            cast["to"]["data_type"].as_str(),
            inner["data_type"].as_str(),
            inner["element_type"]["data_type"].as_str()
        ),
        (Some("list"), Some("list"), Some("int"))
    ) {
        return None;
    }
    let mut items: Vec<Value> = Vec::new();
    for part in cast["this"]["array"]["expressions"].as_array()? {
        let Ok(array) = understood(part.get("array")?, "array", &["expressions"]) else {
            return None;
        };
        for value in list(array, "expressions") {
            integer(value)?;
            items.push(value.clone());
        }
    }
    cast["to"] = inner.clone();
    cast["this"]["array"]["expressions"] = Value::Array(items);
    Some(row)
}
