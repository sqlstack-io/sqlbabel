//! The reader's raises in a CASE over a ClickHouse input, `CAST(CAST('<tag>#<id>: <message>' AS INTEGER) AS "NULL")`, which DuckDB raises on the rows that reach that branch. ClickHouse raises the message by `throwIf` on exactly those rows, so the raise holds whether or not ClickHouse evaluates the branch for the other rows.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, literal, predicate, scalar, typed, unsupported,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_text::quoted_text;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, understood,
};
use crate::duckdb::conversion::constants::RAISE_ID_DIGITS;
use crate::duckdb::conversion::models::{Constant, DuckdbType};

/// The message of a reader raise, a text with a site id that no integer cast reads; `None` for any other node.
fn raise_message(node: &Value) -> Option<&str> {
    let Some(("cast", outer)) = node_kind(node) else {
        return None;
    };
    let Some(("cast", inner)) = node_kind(&outer["this"]) else {
        return None;
    };
    let types = (
        outer["to"]["data_type"].as_str(),
        outer["to"]["name"].as_str(),
        inner["to"]["data_type"].as_str(),
        inner["this"]["literal"]["literal_type"].as_str(),
    );
    if !matches!(
        types,
        (Some("custom"), Some("NULL"), Some("int"), Some("string"))
    ) {
        return None;
    }
    let message = inner["this"]["literal"]["value"].as_str()?;
    let (_, rest) = message.split_once('#')?;
    let (id, _) = rest.split_once(':')?;
    (id.len() == RAISE_ID_DIGITS && id.bytes().all(|b| b.is_ascii_hexdigit())).then_some(message)
}

/// Whether a node reads a column, so that ClickHouse computes it per row instead of once, as it would a constant `throwIf`.
fn reads_column(node: &Value) -> bool {
    match node {
        Value::Object(fields) => fields.contains_key("column") || fields.values().any(reads_column),
        Value::Array(items) => items.iter().any(reads_column),
        _ => false,
    }
}

/// One branch of a CASE as `if` takes it, `None` where it raises, and the CASE's type, which every other branch shares.
fn branch(
    result: &Value,
    ty: Option<DuckdbType>,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(Option<String>, Option<DuckdbType>), Refusal> {
    if raise_message(result).is_some() {
        return Ok((None, ty));
    }
    let (sql, other) = scalar(result, input, log)?;
    if ty.is_some_and(|known| known != other) {
        return Err(unsupported("case"));
    }
    Ok((Some(sql), Some(other)))
}

/// A branch that raises the reader's `message` on exactly the rows `reached` holds for, as a NULL of any type elsewhere.
fn raise(message: &str, reached: &str) -> String {
    format!(
        "if(throwIf({reached}, {}) = 0, NULL, NULL)",
        quoted_text(message)
    )
}

/// A CASE, each WHEN tested in turn and NULL taken as false; a branch that raises raises on exactly the rows that reach it.
pub(crate) fn case(
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let payload = understood(payload, "case", &["whens", "else_"])?;
    let whens = list(payload, "whens");
    let otherwise = field(payload, "else_");
    if raise_message(otherwise).is_some() && !whens.iter().any(reads_column) {
        return Err(unsupported("case"));
    }
    let (last, mut ty) = branch(otherwise, None, input, log)?;
    let mut tested: Vec<(&Value, String, Option<String>)> = Vec::with_capacity(whens.len());
    for when in whens.iter().rev() {
        let Some([condition, result]) = when.as_array().map(Vec::as_slice) else {
            return Err(unsupported("case"));
        };
        let test = predicate(condition, input, log)?;
        if raise_message(result).is_some() && !reads_column(condition) {
            return Err(unsupported("case"));
        }
        let (converted, shared) = branch(result, ty, input, log)?;
        ty = shared;
        tested.push((result, test, converted));
    }
    tested.reverse();
    let ty = ty.ok_or_else(|| unsupported("case"))?;
    let taken: Vec<String> = tested
        .iter()
        .map(|(_, test, _)| format!("ifNull({test}, 0)"))
        .collect();
    let mut raises = false;
    let mut sql = match (last, raise_message(otherwise)) {
        (Some(sql), _) => sql,
        (None, Some(message)) => {
            raises = true;
            raise(message, &format!("NOT ({})", taken.join(" OR ")))
        }
        (None, None) => return Err(unsupported("case")),
    };
    for (k, (result, test, converted)) in tested.iter().enumerate().rev() {
        let then = match (converted, raise_message(result)) {
            (Some(sql), _) => sql.clone(),
            (None, Some(message)) => {
                raises = true;
                let reached = match k {
                    0 => taken[0].clone(),
                    _ => format!("{} AND NOT ({})", taken[k], taken[..k].join(" OR ")),
                };
                raise(message, &reached)
            }
            (None, None) => return Err(unsupported("case")),
        };
        sql = format!("if({test}, {then}, {sql})");
    }
    Ok((if raises { typed(&sql, ty)? } else { sql }, ty))
}

/// The one item of `list_transform([item], lambda p: CASE ... END)[1]` where every branch of the CASE is `p` or a raise: the reader's guarded read of `item`, whose value is the item's own wherever it does not raise.
pub(crate) fn guarded_item<'a>(
    node: &'a Value,
    log: &ProvenanceLog,
) -> Result<Option<&'a Value>, Refusal> {
    let Some(("subscript", subscript)) = node_kind(node) else {
        return Ok(None);
    };
    let Ok(Some(Constant::Int(1))) = literal(&subscript["index"], log).map(|value| value.constant)
    else {
        return Ok(None);
    };
    let Some(("function", call)) = node_kind(&subscript["this"]) else {
        return Ok(None);
    };
    let ([items, lambda], Some("list_transform")) = (
        list(
            call.as_object().ok_or_else(|| unsupported("lambda"))?,
            "args",
        ),
        call["name"].as_str(),
    ) else {
        return Ok(None);
    };
    let (Some(("array", array)), Some(("lambda", lambda))) = (node_kind(items), node_kind(lambda))
    else {
        return Ok(None);
    };
    let [item] = list(
        array.as_object().ok_or_else(|| unsupported("lambda"))?,
        "expressions",
    ) else {
        return Ok(None);
    };
    let [parameter] = list(
        lambda.as_object().ok_or_else(|| unsupported("lambda"))?,
        "parameters",
    ) else {
        return Ok(None);
    };
    let name = identifier(parameter)?;
    let Some(("case", case)) = node_kind(&lambda["body"]) else {
        return Ok(None);
    };
    let case = case.as_object().ok_or_else(|| unsupported("lambda"))?;
    let guarded = list(case, "whens")
        .iter()
        .filter_map(|when| when.as_array().and_then(|pair| pair.get(1)))
        .chain([field(case, "else_")])
        .all(|result| raise_message(result).is_some() || is_parameter(result, &name))
        .then_some(item);
    Ok(guarded)
}

/// Whether a node reads the lambda parameter `name` itself, unqualified.
fn is_parameter(node: &Value, name: &str) -> bool {
    node.get("column").is_some_and(|column| {
        column["table"].is_null()
            && identifier(&column["name"]).is_ok_and(|own| own.eq_ignore_ascii_case(name))
    })
}
