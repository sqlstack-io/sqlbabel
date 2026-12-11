//! Statements after `SET ANSI_MODE = FALSE`, where Databricks gives NULL for a text that names no integer and for a division by zero, and wraps an integer that overflows. Only an INSERT whose SELECT reads no table converts, its values folded to what Databricks stores without ANSI mode: a cast of text to an integer type, a division of integer literals and `+`, `-` and `*` of integer literals whose result fits its type. Anything else is refused by the setting's name, as no rule shows DuckDB evaluates it as Databricks does without ANSI mode.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::support::tree::{
    field, node_kind, refused_syntax, understood,
};
use crate::databricks::conversion::_helpers::support::typing::databricks_type;
use crate::databricks::conversion::models::DatabricksType;

/// The INSERT `node` with each value folded to what Databricks stores without ANSI mode; refused, by the SET's key `key`, for any other statement or value.
pub(crate) fn without_ansi(node: Value, key: &str) -> Result<Value, Refusal> {
    let refusal = |what: &str| {
        refused_syntax(
            key,
            format!(
                "no rule converts {what} after SET ANSI_MODE = FALSE, as no rule shows DuckDB evaluates it as Databricks does without ANSI mode"
            ),
        )
    };
    let Some(("insert", insert)) = node_kind(&node) else {
        return Err(refusal("a statement other than an INSERT"));
    };
    let query = field(
        insert.as_object().ok_or_else(|| refusal("this INSERT"))?,
        "query",
    );
    let Some(("select", select)) = node_kind(query) else {
        return Err(refusal("an INSERT other than of a SELECT"));
    };
    let select = understood(select, "select", &["expressions"])
        .map_err(|_| refusal("an INSERT of a SELECT that reads a table or clauses"))?;
    let mut expressions: Vec<Value> = Vec::new();
    for expression in field(select, "expressions")
        .as_array()
        .into_iter()
        .flatten()
    {
        expressions.push(folded(expression).map_err(|what| refusal(&what))?);
    }
    let mut node = node;
    if let Some(slot) = node.pointer_mut("/insert/query/select/expressions") {
        *slot = Value::Array(expressions);
    }
    Ok(node)
}

/// `node` as Databricks evaluates it without ANSI mode, where that differs from ANSI mode only by a NULL in place of a raise; `Err` names what no rule folds.
fn folded(node: &Value) -> Result<Value, String> {
    let Some((kind, payload)) = node_kind(node) else {
        return Err("a value the statement names no single node for".to_owned());
    };
    match kind {
        "literal" | "null" | "boolean" => Ok(node.clone()),
        "alias" | "paren" => {
            let mut node = node.clone();
            let inner = folded(field_of(payload, "this"))?;
            if let Some(slot) = node.pointer_mut(&format!("/{kind}/this")) {
                *slot = inner;
            }
            Ok(node)
        }
        "add" | "sub" | "mul" | "neg" => integer(node)?
            .map(|_| node.clone())
            .ok_or_else(|| format!("`{kind}` of operands other than integer literals")),
        "div" => match (
            integer(field_of(payload, "left"))?,
            integer(field_of(payload, "right"))?,
        ) {
            (Some(_), Some((0, _))) => Ok(null_of(&json!({ "data_type": "double" }))),
            (Some(_), Some(_)) => Ok(node.clone()),
            _ => Err("a division of operands other than integer literals".to_owned()),
        },
        "cast" => cast(node, payload),
        other => Err(format!("`{other}`")),
    }
}

/// `CAST(x AS integer type)`: text of digits keeps its value where the type holds it and is NULL where it does not, text of letters alone is NULL, and an integer literal must fit the type; a cast of NULL stays NULL.
fn cast(node: &Value, payload: &Value) -> Result<Value, String> {
    let to = field_of(payload, "to");
    let bounds = integer_bounds(databricks_type(to).map_err(|refusal| refusal.reason)?)
        .ok_or_else(|| "a cast to a type other than an integer type".to_owned())?;
    let inner = field_of(payload, "this");
    if let Some(("literal", literal)) = node_kind(inner)
        && matches!(
            field_of(literal, "literal_type").as_str(),
            Some("string" | "raw_string")
        )
    {
        let text = field_of(literal, "value").as_str().unwrap_or_default();
        return match digits(text) {
            Some(value) if (bounds.0..=bounds.1).contains(&value) => Ok(node.clone()),
            Some(_) => Ok(null_of(to)),
            None if text.bytes().all(|byte| byte.is_ascii_alphabetic()) => Ok(null_of(to)),
            None => Err(format!("a cast of the text `{text}` to an integer type")),
        };
    }
    let inner = folded(inner)?;
    if null_cast(&inner) {
        return Ok(null_of(to));
    }
    match integer(&inner)? {
        Some((value, _)) if (bounds.0..=bounds.1).contains(&value) => Ok(node.clone()),
        Some(_) => Err("a cast of an integer the type does not hold".to_owned()),
        None => Err("a cast of a value other than text, NULL or an integer literal".to_owned()),
    }
}

/// The value and whether it is a BIGINT of an integer literal, or of `+`, `-` and `*` over them; `None` for any other node, `Err` where the result overflows its type, which Databricks wraps without ANSI mode while DuckDB raises. A minus written on a number literal is part of the literal, as Spark's grammar reads it (`MINUS? INTEGER_VALUE`), so `-2147483648` is an INT; a minus on any other operand, `-(2147483648)` included, keeps the operand's width.
fn integer(node: &Value) -> Result<Option<(i128, bool)>, String> {
    let Some((kind, payload)) = node_kind(node) else {
        return Ok(None);
    };
    let fits = |value: i128, wide: bool| {
        let (low, high) = match wide {
            true => (i128::from(i64::MIN), i128::from(i64::MAX)),
            false => (i128::from(i32::MIN), i128::from(i32::MAX)),
        };
        (low..=high).contains(&value)
    };
    let checked = |value: i128, wide: bool| match fits(value, wide) {
        true => Ok(Some((value, wide))),
        false => Err(format!(
            "integer arithmetic whose result {value} overflows {}",
            if wide { "BIGINT" } else { "INT" }
        )),
    };
    match kind {
        "literal" if field_of(payload, "literal_type").as_str() == Some("number") => {
            let value = field_of(payload, "value").as_str().and_then(digits);
            Ok(value
                .filter(|value| fits(*value, true))
                .map(|value| (value, !fits(value, false))))
        }
        "paren" => integer(field_of(payload, "this")),
        "neg" => {
            let operand = field_of(payload, "this");
            let signed = matches!(node_kind(operand), Some(("literal", _)));
            match integer(operand)? {
                Some((value, _)) if signed => checked(-value, !fits(-value, false)),
                Some((value, wide)) => checked(-value, wide),
                None => Ok(None),
            }
        }
        "add" | "sub" | "mul" => {
            let (Some((left, left_wide)), Some((right, right_wide))) = (
                integer(field_of(payload, "left"))?,
                integer(field_of(payload, "right"))?,
            ) else {
                return Ok(None);
            };
            let value = match kind {
                "add" => left + right,
                "sub" => left - right,
                _ => left * right,
            };
            checked(value, left_wide || right_wide)
        }
        _ => Ok(None),
    }
}

/// The smallest and largest value of an integer type; `None` for any other type.
fn integer_bounds(data_type: DatabricksType) -> Option<(i128, i128)> {
    match data_type {
        DatabricksType::TinyInt => Some((i128::from(i8::MIN), i128::from(i8::MAX))),
        DatabricksType::SmallInt => Some((i128::from(i16::MIN), i128::from(i16::MAX))),
        DatabricksType::Int => Some((i128::from(i32::MIN), i128::from(i32::MAX))),
        DatabricksType::BigInt => Some((i128::from(i64::MIN), i128::from(i64::MAX))),
        _ => None,
    }
}

/// The value of `text` written as digits with an optional sign, and nothing else; `None` for other text, or digits beyond what an i128 holds.
fn digits(text: &str) -> Option<i128> {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if unsigned.is_empty() {
        return None;
    }
    let mut value: i128 = 0;
    for byte in unsigned.bytes() {
        let digit = char::from(byte).to_digit(10)?;
        value = value.checked_mul(10)?.checked_add(i128::from(digit))?;
    }
    Some(match text.starts_with('-') {
        true => -value,
        false => value,
    })
}

/// `CAST(NULL AS to)`.
fn null_of(to: &Value) -> Value {
    json!({ "cast": { "this": { "null": null }, "to": to } })
}

/// Whether `node` is `CAST(NULL AS type)`.
fn null_cast(node: &Value) -> bool {
    node.pointer("/cast/this") == Some(&json!({ "null": null }))
}

/// The field `name` of a payload, `Value::Null` when absent.
fn field_of<'a>(payload: &'a Value, name: &str) -> &'a Value {
    payload.get(name).unwrap_or(&Value::Null)
}
