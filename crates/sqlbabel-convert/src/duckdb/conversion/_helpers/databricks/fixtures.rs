//! Normalise literal UNION ALL inputs before both rendering and collecting column facts.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::name;
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::expressions::temporal::{
    naive_instant, time_micros, unit_type,
};
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, list, node_kind, outside, understood,
};
use crate::duckdb::conversion::constants::{MICROS_PER_DAY, NANOSECOND_DIGITS};
use crate::duckdb::conversion::models::DuckdbType;

fn calendar_part(op: &str) -> bool {
    matches!(
        op,
        "year"
            | "month"
            | "day"
            | "hour"
            | "minute"
            | "second"
            | "dayofyear"
            | "dayofweek"
            | "quarter"
            | "week"
            | "isodow"
    )
}

fn clock_consumer(item: &Value) -> bool {
    let mut value = &item["alias"]["this"];
    while let Some(paren) = value.get("paren") {
        value = &paren["this"];
    }
    if value.get("column").is_some()
        || value["cast"]["this"].get("window_function").is_some()
        || matches!(scalar(&value["function"]), Ok((op, _)) if op == "strftime" || calendar_part(&op))
        || matches!(scalar(&value["cast"]["this"]["function"]), Ok((op, _)) if calendar_part(&op))
        || matches!(target_type(&value["cast"]["to"]), Ok(DuckdbType::Date))
        || value["case"]["whens"].as_array().is_some_and(|pairs| {
            pairs.iter().all(|p| p[1].get("boolean").is_some()) && value["case"]["else_"].is_null()
        })
    {
        return true;
    }
    matches!(
        node_kind(value),
        Some((
            "eq" | "neq"
                | "lt"
                | "lte"
                | "gt"
                | "gte"
                | "null_safe_eq"
                | "null_safe_neq"
                | "is_null"
                | "between",
            _
        ))
    )
}

/// Mixed comparisons can overflow when DuckDB promotes a regular timestamp to nanoseconds.
pub(super) fn exact_clock_inputs(select: &Payload) -> Option<Payload> {
    if !list(select, "expressions").iter().all(clock_consumer) {
        return None;
    }
    let mut result = select.clone();
    let mut stack = result.values_mut().collect::<Vec<_>>();
    let mut changed = false;
    while let Some(value) = stack.pop() {
        match value {
            Value::Array(items) => stack.extend(items),
            Value::Object(fields) => {
                if fields.get("function").is_some_and(|call| {
                    let Ok((op, args)) = scalar(call) else {
                        return true;
                    };
                    match op.as_str() {
                        "strftime" | "make_timestamp_ns" | "epoch_ns" | "count" => false,
                        "make_timestamp" => !matches!(args, [arg] if arg.get("paren").is_some()),
                        _ => !calendar_part(&op),
                    }
                }) || fields.contains_key("subquery_expression")
                    || fields.contains_key("interval")
                    || fields.get("literal_type").and_then(Value::as_str) == Some("timestamp")
                    || ["cast", "try_cast"].iter().any(|key| {
                        fields.get(*key).is_some_and(|cast| {
                            matches!(cast["to"]["data_type"].as_str(), Some("timestamp"))
                        })
                    })
                {
                    return None;
                }
                if let Some(cast) = fields.get_mut("cast")
                    && let Some((ty, NANOSECOND_DIGITS)) = unit_type(&cast["to"])
                {
                    let Ok(_) = understood(&cast["to"], "type", &["data_type", "name", "spelling"])
                    else {
                        return None;
                    };
                    let source = &cast["this"];
                    if source.get("null").is_none() {
                        let Ok(text) = literal(source) else {
                            return None;
                        };
                        match ty {
                            DuckdbType::Timestamp => {
                                naive_instant(text)?.checked_mul(1_000)?;
                            }
                            DuckdbType::Time if time_micros(text)? < MICROS_PER_DAY => {}
                            _ => return None,
                        }
                    }
                    cast["to"] = match ty {
                        DuckdbType::Time => json!({"data_type":"time"}),
                        DuckdbType::Timestamp => json!({"data_type":"timestamp"}),
                        _ => return None,
                    };
                    changed = true;
                }
                stack.extend(fields.values_mut());
            }
            _ => {}
        }
    }
    changed.then_some(result)
}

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
