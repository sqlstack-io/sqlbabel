//! Normalise literal UNION ALL inputs before both rendering and collecting column facts.

use serde_json::{Value, json};
use sqlbabel_blocks::steps::constants::STEP_CALL;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::name;
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::expressions::temporal::{
    naive_instant, time_micros, unit_type,
};
use crate::duckdb::conversion::_helpers::support::open_input::input_open;
use crate::duckdb::conversion::_helpers::support::recognition::weekday;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, list, node_kind, outside, understood,
};
use crate::duckdb::conversion::constants::{
    MAX_FRACTION_DIGITS, MICROS_PER_DAY, NANOSECOND_DIGITS,
};
use crate::duckdb::conversion::models::DuckdbType;

fn calendar_part(op: &str) -> bool {
    matches!(
        op,
        "year"
            | "isoyear"
            | "last_day"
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
        || matches!(scalar(&value["function"]), Ok((op, _)) if matches!(op.as_str(), "strftime" | "sha256") || calendar_part(&op))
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

fn clock_predicate(item: &Value, ordinal: &str) -> bool {
    let mut value = &item["alias"]["this"];
    while let Some(paren) = value.get("paren") {
        value = &paren["this"];
    }
    let Some((op, payload)) = node_kind(value) else {
        return false;
    };
    let operands: &[&str] = match op {
        "between" => &["this", "low", "high"],
        "is_null" => &["this"],
        "eq" | "neq" | "lt" | "lte" | "gt" | "gte" | "null_safe_eq" | "null_safe_neq" => {
            &["left", "right"]
        }
        _ => return false,
    };
    operands.iter().all(|key| {
        name(&payload[*key]["column"]["name"]).is_ok_and(|id| !id.eq_ignore_ascii_case(ordinal))
    })
}

/// Whole-second formats cannot observe the remainder discarded by a microsecond floor.
fn whole_second_format(value: &Value) -> bool {
    let Ok((op, [arg, pattern])) = scalar(&value["function"]) else {
        return false;
    };
    matches!(op.as_str(), "strftime")
        && arg.get("column").is_some()
        && literal(pattern).is_ok_and(|text| !["%f", "%g", "%n"].iter().any(|s| text.contains(s)))
}

fn whole_time(cast: &Value) -> Option<Value> {
    if unit_type(&cast["to"]) != Some((DuckdbType::Time, NANOSECOND_DIGITS)) {
        return None;
    }
    let mut result = cast.clone();
    if cast["this"].get("null").is_none() {
        let Ok(text) = literal(&cast["this"]) else {
            return None;
        };
        let whole = match text.split_once('.') {
            None => text,
            Some((clock, fraction))
                if !fraction.is_empty()
                    && fraction.len() <= NANOSECOND_DIGITS
                    && fraction.bytes().all(|b| b.is_ascii_digit()) =>
            {
                clock
            }
            _ => return None,
        };
        if time_micros(whole)? >= MICROS_PER_DAY {
            return None;
        }
        result["this"]["literal"]["value"] = Value::from(whole);
    }
    result["to"] = json!({"data_type":"time"});
    Some(result)
}

/// Keep signed epoch nanoseconds for predicates and floor only when the result is unchanged.
fn submicro_inputs(node: &Value) -> Option<Payload> {
    let Ok(select) = understood(node, "select", &["expressions", "with", "from", "order_by"])
    else {
        return None;
    };
    let [relation] = field(select, "from")["expressions"].as_array()?.as_slice() else {
        return None;
    };
    relation.get("table")?;
    let Ok(_) = understood(field(select, "with"), "with", &["ctes"]) else {
        return None;
    };
    let [cte] = field(select, "with")["ctes"].as_array()?.as_slice() else {
        return None;
    };
    let [term] = field(select, "order_by")["expressions"]
        .as_array()?
        .as_slice()
    else {
        return None;
    };
    let Ok(key) = name(&term["this"]["column"]["name"]) else {
        return None;
    };
    let items = list(select, "expressions");
    let compare = items.iter().all(|item| clock_predicate(item, &key));
    let time_parts = items.iter().all(|item| {
        matches!(scalar(&item["alias"]["this"]["cast"]["this"]["function"]), Ok((op, [arg]))
            if matches!(op.as_str(), "hour" | "minute" | "second") && arg.get("column").is_some())
    });
    let nulls = items.iter().all(null_test);
    if !compare && !time_parts && !nulls {
        for item in items {
            if whole_second_format(&item["alias"]["this"]) {
                continue;
            }
            let value = &item["alias"]["this"];
            let cast = match scalar(&value["function"]) {
                Ok((op, [date]))
                    if matches!(op.as_str(), "last_day")
                        && matches!(target_type(&date["cast"]["to"]), Ok(DuckdbType::Date)) =>
                {
                    &date["cast"]
                }
                _ => &value["cast"],
            };
            let Ok((op, [arg])) = scalar(&cast["this"]["function"]) else {
                return None;
            };
            let stamp = if calendar_part(&op) {
                arg
            } else {
                &cast["this"]
            };
            if !matches!(scalar(&stamp["function"]), Ok((op, [arg])) if op == "make_timestamp" && arg["paren"]["this"].get("sub").is_some())
            {
                return None;
            }
        }
    }
    let mut rows = match positional_rows(&cte["this"]) {
        Ok(Some(rows)) => rows,
        Ok(None) if cte["this"]["select"]["expressions"].is_array() => cte["this"].clone(),
        _ => return None,
    };
    let mut stack = vec![&mut rows];
    while let Some(row) = stack.pop() {
        if row.get("union").is_some() {
            for (field, child) in row["union"].as_object_mut()? {
                if matches!(field.as_str(), "left" | "right") {
                    stack.push(child);
                }
            }
            continue;
        }
        for cell in row["select"]["expressions"].as_array_mut()? {
            let Ok(id) = name(&cell["alias"]["alias"]) else {
                return None;
            };
            let cast = cell["alias"]["this"].get_mut("cast")?;
            if id.eq_ignore_ascii_case(&key) {
                integer(&cast["this"])?;
                if !matches!(
                    target_type(&cast["to"]),
                    Ok(DuckdbType::Decimal { scale: 0, .. })
                ) {
                    return None;
                }
                continue;
            }
            let Ok(_) = understood(&cast["to"], "type", &["data_type", "name", "spelling"]) else {
                return None;
            };
            if time_parts
                || nulls && unit_type(&cast["to"]) == Some((DuckdbType::Time, NANOSECOND_DIGITS))
            {
                *cast = whole_time(cast)?;
                continue;
            }
            if unit_type(&cast["to"]) != Some((DuckdbType::Timestamp, NANOSECOND_DIGITS)) {
                return None;
            }
            if cast["this"].get("null").is_none() {
                let Ok(text) = literal(&cast["this"]) else {
                    return None;
                };
                let (kept, nanos) = stamp_parts(text)?;
                if compare {
                    let number = json!({"literal":{"literal_type":"number","value":nanos.unsigned_abs().to_string()}});
                    cast["this"] = if nanos < 0 {
                        json!({"neg":{"this":number}})
                    } else {
                        number
                    };
                } else {
                    cast["this"]["literal"]["value"] = Value::from(kept);
                }
            }
            cast["to"] = json!({"data_type": if compare {"big_int"} else {"timestamp"}});
        }
    }
    let mut result = select.clone();
    result.get_mut("with")?["ctes"][0]["this"] = rows;
    Some(result)
}

fn stamp_parts(text: &str) -> Option<(&str, i64)> {
    if let Some(micros) = naive_instant(text) {
        return Some((text, micros.checked_mul(1_000)?));
    }
    let (whole, fraction) = text.split_once('.')?;
    if !fraction.bytes().all(|b| b.is_ascii_digit()) || fraction.len() > NANOSECOND_DIGITS {
        return None;
    }
    let kept = text.get(..whole.len() + 1 + MAX_FRACTION_DIGITS)?;
    let Ok(nanos) = format!("{:0<3}", &fraction[MAX_FRACTION_DIGITS..]).parse::<i64>() else {
        return None;
    };
    let instant = naive_instant(kept)?
        .checked_mul(1_000)?
        .checked_add(nanos)?;
    (instant < i64::MAX).then_some((kept, instant))
}

fn formatted_null(item: &Value) -> bool {
    let mut value = &item["alias"]["this"];
    if let Some(concat) = value.get("concat") {
        if literal(&concat["right"]).is_err() {
            return false;
        }
        value = &concat["left"];
    }
    let Ok((op, [arg, pattern])) = scalar(&value["function"]) else {
        return false;
    };
    if !matches!(op.as_str(), "strftime") || literal(pattern).is_err() {
        return false;
    }
    let clock = match scalar(&arg["function"]) {
        Ok((zone, [_, clock])) if matches!(zone.as_str(), "timezone") => clock,
        _ => arg,
    };
    clock["cast"]["this"].get("null").is_some()
}

fn null_test(item: &Value) -> bool {
    let value = &item["alias"]["this"]["paren"]["this"]["case"];
    matches!(value["whens"].as_array().map(Vec::as_slice), Some([pair])
        if pair[0]["is_null"]["this"].get("column").is_some()
            && pair[1].get("boolean").is_some()
            && value["else_"].is_null() && value["this"].is_null())
}

fn literal_clock_row(node: &Value) -> bool {
    let Ok(_) = understood(node, "select", &["expressions", "with", "from"]) else {
        return false;
    };
    let Some([cte]) = node["with"]["ctes"].as_array().map(Vec::as_slice) else {
        return false;
    };
    let Ok(row) = understood(&cte["this"]["select"], "select", &["expressions"]) else {
        return false;
    };
    list(row, "expressions").iter().all(|item| {
        let value = &item["alias"]["this"];
        value["cast"]["this"].get("literal").is_some()
            || matches!(scalar(&value["function"]), Ok((op, [_])) if op == "unhex")
    })
}

/// Mixed clock comparisons can overflow; a weekday shift is checked as its date operand.
pub(super) fn exact_clock_inputs(node: &Value) -> Result<Option<Payload>, Refusal> {
    let mut shifted = node.clone();
    let mut dated = false;
    if let Some(items) = shifted["expressions"].as_array_mut() {
        for item in items {
            let value = &item["alias"]["this"];
            let date = match scalar(&value["function"]) {
                Ok((name, [id, date, _, _]))
                    if name == STEP_CALL
                        && matches!(
                            id["literal"]["value"].as_str(),
                            Some("snowflake.next_day" | "snowflake.previous_day")
                        ) =>
                {
                    Some(date.clone())
                }
                _ => weekday(value).map(|[_, date, _, _]| date),
            };
            if let Some(date) = date {
                item["alias"]["this"] = date;
                dated = true;
            }
        }
    }
    if !dated {
        return Ok(narrowed(node));
    }
    Ok(narrowed(&shifted).map(|mut result| {
        result.insert("expressions".to_owned(), node["expressions"].clone());
        result
    }))
}

fn narrowed(node: &Value) -> Option<Payload> {
    let select = node.as_object()?;
    let items = list(select, "expressions");
    let nulls = (items.iter().all(formatted_null) || items.iter().all(null_test))
        && literal_clock_row(node);
    if !nulls && !items.iter().all(clock_consumer) {
        return None;
    }
    let mut result = select.clone();
    let mut stack = result.values_mut().collect::<Vec<_>>();
    let mut changed = false;
    while let Some(value) = stack.pop() {
        match value {
            Value::Array(items) => stack.extend(items),
            Value::Object(fields) => {
                if nulls
                    && let Some(call) = fields.get("function")
                    && matches!(scalar(call), Ok((op, [_])) if op == "unhex")
                {
                    continue;
                }
                if fields.get("function").is_some_and(|call| {
                    let Ok((op, args)) = scalar(call) else {
                        return true;
                    };
                    match op.as_str() {
                        "strftime" | "make_timestamp_ns" | "epoch_ns" | "count" | "sha256" => false,
                        "timezone" if nulls => false,
                        "make_timestamp" => !matches!(args, [arg] if arg.get("paren").is_some()),
                        _ => !calendar_part(&op),
                    }
                }) || fields.contains_key("subquery_expression")
                    || fields.contains_key("interval")
                    || fields.get("literal_type").and_then(Value::as_str) == Some("timestamp")
                    || !nulls
                        && ["cast", "try_cast"].iter().any(|key| {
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
                    if input_open() {
                        return submicro_inputs(node);
                    }
                    let source = &cast["this"];
                    if source.get("null").is_none() {
                        let Ok(text) = literal(source) else {
                            return None;
                        };
                        match ty {
                            DuckdbType::Timestamp => {
                                let Some(micros) = naive_instant(text) else {
                                    return submicro_inputs(node);
                                };
                                micros.checked_mul(1_000)?;
                            }
                            DuckdbType::Time => {
                                let Some(micros) = time_micros(text) else {
                                    return submicro_inputs(node);
                                };
                                if micros >= MICROS_PER_DAY {
                                    return None;
                                }
                            }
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
            if item["paren"]["this"]["neg"]["this"]["cast"].is_object() {
                *item = field(understood(&item["paren"], "paren", &["this"])?, "this").clone();
            }
            if item.get("alias").is_none() {
                if id.is_null()
                    || (!matches!(scalar(&item["function"]), Ok((op, [_])) if op == "unhex")
                        && !["literal", "neg", "cast", "boolean", "null"]
                            .iter()
                            .any(|key| item.get(*key).is_some()))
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
