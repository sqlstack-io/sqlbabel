//! Normalize a single-use constant column to a list BigQuery can represent.

use serde_json::{Value, json};

use crate::duckdb::conversion::_helpers::support::tree::{field, identifier, list, understood};
use crate::duckdb::conversion::constants::FUNCTION_KIND;

/// Apply an integer-list cast or flatten to the sole input column it consumes before converting the query.
pub(crate) fn normalized_lists(node: &Value) -> Option<Value> {
    let select = node.get("select")?;
    let [item] = select.get("expressions")?.as_array()?.as_slice() else {
        return None;
    };
    let projection = item.get("alias")?.get("this")?;
    let (column, unnest, target) = if let Some(cast) = projection.get("cast") {
        let Ok(cast) = understood(cast, "cast", &["this", "to"]) else {
            return None;
        };
        let target = field(cast, "to");
        if !matches!(target["data_type"].as_str(), Some("array" | "list"))
            || !matches!(target["element_type"]["data_type"].as_str(), Some("int"))
        {
            return None;
        }
        (field(cast, "this"), false, Some(target))
    } else {
        let call = projection.get(FUNCTION_KIND)?;
        let name = call.get("name")?.as_str()?.to_ascii_lowercase();
        let Ok(call) = understood(call, FUNCTION_KIND, &["name", "args", "set_quantifier"]) else {
            return None;
        };
        if !matches!(field(call, "set_quantifier").as_str(), None | Some("none")) {
            return None;
        }
        match (name.as_str(), list(call, "args")) {
            ("flatten", [column]) => (column, false, None),
            ("unnest", [column, option]) if two_levels(option) => (column, true, None),
            _ => return None,
        }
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
    if !cte.get("columns")?.as_array()?.is_empty() {
        return None;
    }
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
        let Ok(alias) = identifier(&item["alias"]["alias"]) else {
            return None;
        };
        if !unnest && !field(order, "all").is_null() {
            return None;
        }
        for key in list(order, "expressions") {
            let name = bare_column(key.get("this")?)?;
            if name.eq_ignore_ascii_case(&column_name)
                || (!unnest && name.eq_ignore_ascii_case(&alias))
            {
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
    *rows = normalized_rows(rows.take(), index, target)?;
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

/// Parse only bracketed decimal integers. DuckDB's more general list text is not JSON.
fn integer_list(text: &str) -> Option<Value> {
    let body = text.strip_prefix('[')?.strip_suffix(']')?.trim_matches(' ');
    let mut items: Vec<Value> = Vec::new();
    if !body.is_empty() {
        for item in body.split(',') {
            let Ok(number) = item.trim_matches(' ').parse::<i32>() else {
                return None;
            };
            let literal = json!({"literal":{"literal_type":"number","value":number.unsigned_abs().to_string()}});
            items.push(if number < 0 {
                json!({"neg":{"this":literal}})
            } else {
                literal
            });
        }
    }
    Some(json!({"array":{"expressions":items}}))
}

/// Keep the explicit scalar type even for empty inner lists. Only integer literals avoid changing coercions between levels.
fn normalized_rows(mut row: Value, index: usize, target: Option<&Value>) -> Option<Value> {
    if let Some(union) = row.get_mut("union") {
        if union["all"] != true || understood(union, "union", &["left", "right", "all"]).is_err() {
            return None;
        }
        for key in ["left", "right"] {
            let branch = union.get_mut(key)?;
            *branch = normalized_rows(branch.take(), index, target)?;
        }
        return Some(row);
    }
    if understood(row.get("select")?, "select", &["expressions"]).is_err() {
        return None;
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
    if let Some(target) = target {
        if !matches!(cast["to"]["data_type"].as_str(), Some("var_char"))
            || !cast["to"]["length"].is_null()
        {
            return None;
        }
        if cast["this"].get("null").is_none() {
            let literal = &cast["this"]["literal"];
            if !matches!(literal["literal_type"].as_str(), Some("string")) {
                return None;
            }
            cast["this"] = integer_list(literal["value"].as_str()?)?;
        }
        cast["to"] = target.clone();
        return Some(row);
    }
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
    if cast["this"].get("null").is_some() {
        cast["to"] = inner.clone();
        return Some(row);
    }
    let mut items: Vec<Value> = Vec::new();
    for part in cast["this"]["array"]["expressions"].as_array()? {
        if part.get("null").is_some() {
            continue;
        }
        let Ok(array) = understood(part.get("array")?, "array", &["expressions"]) else {
            return None;
        };
        for value in list(array, "expressions") {
            if value.get("null").is_none() {
                integer(value)?;
            }
            items.push(value.clone());
        }
    }
    cast["to"] = inner.clone();
    cast["this"]["array"]["expressions"] = Value::Array(items);
    Some(row)
}
