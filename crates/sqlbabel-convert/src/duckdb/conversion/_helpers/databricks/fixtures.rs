//! Normalise literal UNION ALL inputs before both rendering and collecting column facts.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::name;
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::tree::{field, list, outside, understood};
use crate::duckdb::conversion::models::DuckdbType;

/// Give positional rows the first branch's names and distribute exact decimal casts over integer literals.
pub(super) fn positional_rows(node: &Value) -> Result<Option<Value>, Refusal> {
    let (source, replacement) = if node.get("union").is_some() {
        (node, None)
    } else if node["select"]["expressions"][0]["star"]["replace"].is_array() {
        let select = understood(&node["select"], "select", &["expressions", "from"])?;
        let from = understood(field(select, "from"), "from", &["expressions"])?;
        let ([item], [relation]) = (list(select, "expressions"), list(from, "expressions")) else {
            return Ok(None);
        };
        let sub = understood(&relation["subquery"], "subquery", &["this"])?;
        let star = understood(&item["star"], "star", &["replace"])?;
        let [replacement] = list(star, "replace") else {
            return Ok(None);
        };
        let alias = understood(replacement, "alias", &["this", "alias"])?;
        let cast = understood(&field(alias, "this")["cast"], "cast", &["this", "to"])?;
        let column = understood(&field(cast, "this")["column"], "column", &["name"])?;
        let key = name(field(column, "name"))?;
        let to = field(cast, "to");
        let DuckdbType::Decimal {
            precision,
            scale: 0,
        } = target_type(to)?
        else {
            return Ok(None);
        };
        if key != name(field(alias, "alias"))? {
            return Ok(None);
        }
        (field(sub, "this"), Some((key, to, precision)))
    } else {
        return Ok(None);
    };

    let mut first = source;
    while let Some(union) = first.get("union") {
        first = &union["left"];
    }
    let first = understood(&first["select"], "select", &["expressions"])?;
    let names = list(first, "expressions")
        .iter()
        .map(|item| &item["alias"]["alias"])
        .collect::<Vec<_>>();
    let mut tree = source.clone();
    let mut stack = vec![&mut tree];
    while let Some(row) = stack.pop() {
        if row.get("union").is_some() {
            for (key, branch) in row["union"].as_object_mut().into_iter().flatten() {
                if matches!(key.as_str(), "left" | "right") {
                    stack.push(branch);
                }
            }
            continue;
        }
        let Some(items) = row["select"]["expressions"].as_array_mut() else {
            return Ok(None);
        };
        let mut replaced = false;
        for (item, id) in items.iter_mut().zip(&names) {
            if item.get("alias").is_none() {
                if id.is_null()
                    || !["literal", "neg", "cast", "boolean", "null"]
                        .iter()
                        .any(|key| item.get(*key).is_some())
                {
                    return Ok(None);
                }
                *item = json!({"alias":{"alias":id,"this":item.take()}});
            }
            if let Some((key, to, precision)) = &replacement
                && name(id)? == *key
            {
                let value = &mut item["alias"]["this"];
                if integer(value).is_none()
                    || value["literal"]["value"]
                        .as_str()
                        .is_none_or(|s| s.len() > usize::from(*precision))
                {
                    return Err(outside(
                        "cast",
                        "expected integer literals for decimal replacement".to_owned(),
                    ));
                }
                *value = json!({"cast":{"this":value.take(),"to":to}});
                replaced = true;
            }
        }
        if replacement.is_some() && !replaced {
            return Ok(None);
        }
    }
    Ok(Some(tree))
}
