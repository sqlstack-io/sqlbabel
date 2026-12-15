//! Lower an ordered mode to a frequency table and an ordered first value.

use serde_json::{Value, json};

use crate::duckdb::conversion::_helpers::support::tree::{bare_column, field, list, understood};
use crate::duckdb::conversion::constants::{FUNCTION_KIND, WITHIN_GROUP_KIND};

/// COUNT(x) gives the NULL bucket zero votes while keeping groups containing only NULLs.
pub(crate) fn ordered_mode(node: &Value) -> Option<Value> {
    let select = node.get("select")?;
    let (item, groups) = select.get("expressions")?.as_array()?.split_last()?;
    let within = item.get("alias")?.get("this")?.get(WITHIN_GROUP_KIND)?;
    let call = within.get("this")?.get(FUNCTION_KIND)?;
    if !call.get("name")?.as_str()?.eq_ignore_ascii_case("mode")
        || !matches!(call.get("set_quantifier")?.as_str(), Some("none"))
        || understood(call, FUNCTION_KIND, &["name", "set_quantifier"]).is_err()
        || understood(within, WITHIN_GROUP_KIND, &["this", "order_by"]).is_err()
    {
        return None;
    }
    let [key] = within.get("order_by")?.as_array()?.as_slice() else {
        return None;
    };
    let value = key.get("this")?;
    let mut names = vec![bare_column(value)?];
    let Ok(block) = understood(
        select,
        "select",
        &["with", "from", "expressions", "group_by", "order_by"],
    ) else {
        return None;
    };
    let grouping = field(block, "group_by");
    if !grouping.is_null() {
        let Ok(keys) = understood(grouping, "group_by", &["expressions"]) else {
            return None;
        };
        let keys = list(keys, "expressions");
        if keys.len() != groups.len() || keys.is_empty() {
            return None;
        }
        for (group, key) in groups.iter().zip(keys) {
            let name = bare_column(group)?;
            if !name.eq_ignore_ascii_case(&bare_column(key)?) {
                return None;
            }
            names.push(name);
        }
    } else if !groups.is_empty() {
        return None;
    }
    if let Some(order) = field(block, "order_by").as_object() {
        for key in list(order, "expressions") {
            names.push(bare_column(key.get("this")?)?);
        }
    }
    let mut frequency = String::from("freq");
    while names
        .iter()
        .any(|name| name.eq_ignore_ascii_case(&frequency))
    {
        frequency.push('_');
    }
    let mut keys = groups.to_vec();
    keys.push(value.clone());
    let mut columns = keys.clone();
    columns.push(json!({"alias": {
        "this": {"function": {"name": "count", "args": [value]}}, "alias": {"name": frequency}
    }}));
    let mut query = node.clone();
    query["select"]["from"] = json!({"expressions": [{"subquery": {"this": {"select": {
        "expressions": columns, "from": select.get("from")?, "group_by": {"expressions": keys}
    }}}}]});
    query["select"]["expressions"][groups.len()]["alias"]["this"] = json!({"aggregate_function": {
        "name": "first", "args": [value], "order_by": [
            {"this": {"column": {"name": {"name": frequency}}}, "desc": true}, key
        ]
    }});
    Some(query)
}
