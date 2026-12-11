//! ARRAY values as DuckDB lists: literals, subscripts, the array functions, and the result column BigQuery writes.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::expression;
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::support::guards::{conditions, guarded, part, typed};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, list, node_kind, outside, refused_function, understood,
};
use crate::bigquery::conversion::constants::{
    ARRAY_EMPTY_ERRORS, ARRAY_INDEX_OVERFLOW_ERROR, ARRAY_INDEX_UNDERFLOW_ERROR,
    ARRAY_NULL_ELEMENT_ERROR, ARRAY_RULE, GENERATE_ARRAY_STEP_ERROR,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// `ARRAY_LENGTH`, `ARRAY_REVERSE`, `ARRAY_CONCAT`, `ARRAY_FIRST`, `ARRAY_LAST`, `ARRAY_TO_STRING` and `[...]`.
pub(crate) fn array_call(
    name: &str,
    values: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let known = matches!(
        name,
        "ARRAY"
            | "ARRAY_LENGTH"
            | "ARRAY_REVERSE"
            | "ARRAY_CONCAT"
            | "ARRAY_FIRST"
            | "ARRAY_LAST"
            | "ARRAY_TO_STRING"
            | "ARRAY_SLICE"
            | "GENERATE_ARRAY"
    );
    known.then(|| {
        let _rule = site.log.rule(ARRAY_RULE);
        let mismatch = || {
            refused_function(
                name,
                format!(
                    "no rule converts {name} of {}",
                    values
                        .iter()
                        .map(|value| value.data_type.name())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
        };
        if matches!(name, "ARRAY") {
            return literal(values).ok_or_else(mismatch);
        }
        if matches!(name, "GENERATE_ARRAY") {
            return generated(values).ok_or_else(mismatch);
        }
        let [array, rest @ ..] = values else {
            return Err(mismatch());
        };
        let Some(element) = array.data_type.array_element() else {
            return Err(mismatch());
        };
        let x = &array.sql;
        match (name, rest) {
            (_, _) if is_null(array) && !matches!(name, "ARRAY_CONCAT") => {
                Ok(null_of(match name {
                    "ARRAY_LENGTH" => BigqueryType::Int64,
                    "ARRAY_REVERSE" | "ARRAY_SLICE" => array.data_type,
                    "ARRAY_TO_STRING" => BigqueryType::String,
                    _ => element,
                }))
            }
            ("ARRAY_LENGTH", []) => Ok(match elements(array) {
                Some(items) => {
                    let length = i64::try_from(items.len()).unwrap_or(i64::MAX);
                    Emitted {
                        sql: length.to_string(),
                        data_type: BigqueryType::Int64,
                        constant: Some(Constant::Int(length)),
                    }
                }
                None => typed(format!("len({x})"), BigqueryType::Int64),
            }),
            ("ARRAY_REVERSE", []) => Ok(Emitted {
                sql: format!("list_reverse({x})"),
                data_type: array.data_type,
                constant: elements(array)
                    .map(|items| Constant::Array(items.iter().rev().cloned().collect())),
            }),
            ("ARRAY_CONCAT", rest) => {
                if rest
                    .iter()
                    .any(|other| other.data_type != array.data_type && !is_null(other))
                {
                    return Err(mismatch());
                }
                if values.iter().any(is_null) {
                    return Ok(null_of(array.data_type));
                }
                let constant = values
                    .iter()
                    .map(elements)
                    .collect::<Option<Vec<_>>>()
                    .map(|parts| Constant::Array(parts.concat()));
                Ok(Emitted {
                    sql: format!(
                        "({})",
                        values
                            .iter()
                            .map(|value| value.sql.as_str())
                            .collect::<Vec<_>>()
                            .join(" || ")
                    ),
                    data_type: array.data_type,
                    constant,
                })
            }
            ("ARRAY_FIRST" | "ARRAY_LAST", []) => {
                let (index, message) = match name {
                    "ARRAY_FIRST" => (1, ARRAY_EMPTY_ERRORS[0]),
                    _ => (-1, ARRAY_EMPTY_ERRORS[1]),
                };
                let empty = part(
                    array,
                    |constant| matches!(constant, Constant::Array(items) if items.is_empty()),
                    format!("len({x}) = 0"),
                );
                Ok(guarded(
                    vec![(conditions(vec![empty]), message)],
                    format!("{x}[{index}]"),
                    element,
                    false,
                ))
            }
            ("ARRAY_SLICE", [start, end])
                if [start, end].iter().all(|bound| {
                    matches!(bound.data_type, BigqueryType::Int64 | BigqueryType::Null)
                }) =>
            {
                if is_null(start) || is_null(end) {
                    return Ok(null_of(array.data_type));
                }
                Ok(typed(
                    format!("list_slice({x}, {}, {})", position(start), position(end)),
                    array.data_type,
                ))
            }
            ("ARRAY_TO_STRING", [delimiter, null_text @ ..])
                if element == BigqueryType::String
                    && delimiter.constant.is_some()
                    && matches!(
                        delimiter.data_type,
                        BigqueryType::String | BigqueryType::Null
                    ) =>
            {
                if is_null(delimiter) || null_text.iter().any(is_null) {
                    return Ok(null_of(BigqueryType::String));
                }
                let items = match null_text {
                    [] => x.clone(),
                    [text] if text.constant.is_some() && text.data_type == BigqueryType::String => {
                        format!("list_transform({x}, lambda e: coalesce(e, {}))", text.sql)
                    }
                    _ => return Err(mismatch()),
                };
                Ok(typed(
                    format!("array_to_string({items}, {})", delimiter.sql),
                    BigqueryType::String,
                ))
            }
            _ => Err(mismatch()),
        }
    })
}

/// `array[OFFSET(i)]`, `[ORDINAL(i)]`, their `SAFE_` forms, and `array[i]`, which reads as OFFSET.
pub(crate) fn subscript(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "subscript", &["this", "index"])?;
    let array = expression(field(node, "this"), site)?;
    let (wrapper, index) = match node_kind(field(node, "index")) {
        Some(("function", call))
            if matches!(
                call.get("name").and_then(Value::as_str),
                Some("OFFSET" | "ORDINAL" | "SAFE_OFFSET" | "SAFE_ORDINAL")
            ) =>
        {
            let call = understood(call, "function", &["name", "args", "set_quantifier"])?;
            let [index] = list(call, "args") else {
                return Err(outside(
                    "subscript",
                    "an array position takes one argument".to_owned(),
                ));
            };
            (field(call, "name").as_str().unwrap_or_default(), index)
        }
        _ => ("OFFSET", field(node, "index")),
    };
    let index = expression(index, site)?;
    let Some(element) = array.data_type.array_element() else {
        return Err(outside(
            "subscript",
            format!("no rule subscripts a {}", array.data_type.name()),
        ));
    };
    if !matches!(index.data_type, BigqueryType::Int64 | BigqueryType::Null) {
        return Err(outside(
            "subscript",
            format!(
                "no rule reads an array position of {}",
                index.data_type.name()
            ),
        ));
    }
    let _rule = site.log.rule(ARRAY_RULE);
    if is_null(&array) || is_null(&index) {
        return Ok(null_of(element));
    }
    let first = i64::from(matches!(wrapper, "ORDINAL" | "SAFE_ORDINAL"));
    let safe = wrapper.starts_with("SAFE_");
    let (x, i) = (&array.sql, &index.sql);
    let position = match index.constant {
        Some(Constant::Int(value)) => (value + 1 - first).to_string(),
        _ if first == 1 => i.clone(),
        _ => format!("({i} + 1)"),
    };
    let known = |test: &dyn Fn(i64) -> bool| match index.constant {
        Some(Constant::Int(value)) => test(value),
        _ => true,
    };
    let below = match known(&|value| value < first) {
        true => part(&index, |_| true, format!("{i} < {first}")),
        false => None,
    };
    let present = match safe {
        true => Some(String::new()),
        false => part(&array, |_| true, format!("{x} IS NOT NULL")),
    };
    let beyond = match (elements(&array), index.constant.as_ref()) {
        _ if safe => None,
        (Some(items), Some(Constant::Int(value))) => {
            let length = i64::try_from(items.len()).unwrap_or(i64::MAX);
            (value + 1 - first > length).then(String::new)
        }
        _ if !known(&|value| value >= first) => None,
        (_, Some(_)) => Some(format!("len({x}) < {position}")),
        _ => Some(format!(
            "len({x}) {} {i}",
            ["<=", "<"][usize::from(first == 1)]
        )),
    };
    Ok(guarded(
        vec![
            (
                conditions(vec![present, below]),
                ARRAY_INDEX_UNDERFLOW_ERROR,
            ),
            (conditions(vec![beyond]), ARRAY_INDEX_OVERFLOW_ERROR),
        ],
        format!("{x}[{position}]"),
        element,
        safe,
    ))
}

/// An ARRAY result column as BigQuery writes it: a NULL array as an empty one, and an error for a NULL element.
pub(crate) fn written(array: &Emitted) -> String {
    let x = &array.sql;
    let duckdb = array.data_type.duckdb_name();
    if is_null(array) {
        return format!("CAST([] AS {duckdb})");
    }
    let holes = part(
        array,
        |constant| matches!(constant, Constant::Array(items) if items.contains(&Constant::Null)),
        format!("list_count({x}) < len({x})"),
    );
    let result = match array.constant {
        Some(_) => x.clone(),
        None => format!("coalesce({x}, [])"),
    };
    guarded(
        vec![(conditions(vec![holes]), ARRAY_NULL_ELEMENT_ERROR)],
        result,
        array.data_type,
        false,
    )
    .sql
}

/// `value`, an array, as `target`: an empty or all-NULL literal takes any element type, and INT64 elements widen.
pub(crate) fn retyped(value: &Emitted, target: BigqueryType) -> Option<Emitted> {
    let element = target.array_element()?;
    let untyped =
        elements(value).is_some_and(|items| items.iter().all(|item| *item == Constant::Null));
    let widened = value.data_type == BigqueryType::ArrayInt64
        && matches!(element, BigqueryType::Float64 | BigqueryType::Numeric);
    (untyped || widened).then(|| Emitted {
        sql: format!("CAST({} AS {})", value.sql, target.duckdb_name()),
        data_type: target,
        constant: value.constant.clone(),
    })
}

/// BigQuery's 0-based array offset as DuckDB's 1-based list position; a negative offset counts from the end in both.
fn position(offset: &Emitted) -> String {
    match offset.constant {
        Some(Constant::Int(value)) if value >= 0 => (value + 1).to_string(),
        Some(Constant::Int(value)) => value.to_string(),
        _ => format!("(CASE WHEN {0} < 0 THEN {0} ELSE {0} + 1 END)", offset.sql),
    }
}

/// `GENERATE_ARRAY` of INT64 bounds and step, raising for a step of 0 as BigQuery does once no argument is NULL.
fn generated(values: &[Emitted]) -> Option<Emitted> {
    if !values
        .iter()
        .all(|value| matches!(value.data_type, BigqueryType::Int64 | BigqueryType::Null))
    {
        return None;
    }
    let (bounds, step) = match values {
        [start, end] => ([start, end], None),
        [start, end, step] => ([start, end], Some(step)),
        _ => return None,
    };
    if values.iter().any(is_null) {
        return Some(null_of(BigqueryType::ArrayInt64));
    }
    let arguments: Vec<&str> = values.iter().map(|value| value.sql.as_str()).collect();
    let series = format!("generate_series({})", arguments.join(", "));
    let Some(step) = step else {
        return Some(typed(series, BigqueryType::ArrayInt64));
    };
    let mut parts: Vec<Option<String>> = bounds
        .iter()
        .map(|bound| part(bound, |_| true, format!("{} IS NOT NULL", bound.sql)))
        .collect();
    parts.push(part(
        step,
        |constant| *constant == Constant::Int(0),
        format!("{} = 0", step.sql),
    ));
    Some(guarded(
        vec![(conditions(parts), GENERATE_ARRAY_STEP_ERROR)],
        series,
        BigqueryType::ArrayInt64,
        false,
    ))
}

/// `[a, b, ...]`, its elements of BigQuery's common supertype: INT64 widens to FLOAT64 or NUMERIC, NULL to any.
fn literal(values: &[Emitted]) -> Option<Emitted> {
    let mut element = BigqueryType::Null;
    for value in values {
        element = match (element, value.data_type) {
            (BigqueryType::Null, other) | (other, BigqueryType::Null) => other,
            (left, right) if left == right => left,
            (BigqueryType::Int64, wide @ (BigqueryType::Float64 | BigqueryType::Numeric))
            | (wide @ (BigqueryType::Float64 | BigqueryType::Numeric), BigqueryType::Int64) => wide,
            _ => return None,
        };
    }
    let data_type = BigqueryType::array_of(element)?;
    let constant = values
        .iter()
        .map(|value| value.constant.clone())
        .collect::<Option<Vec<_>>>()
        .map(Constant::Array);
    let items: Vec<&str> = values.iter().map(|value| value.sql.as_str()).collect();
    Some(Emitted {
        sql: format!(
            "CAST([{}] AS {})",
            items.join(", "),
            data_type.duckdb_name()
        ),
        data_type,
        constant,
    })
}

/// The known elements of a constant array.
fn elements(value: &Emitted) -> Option<&[Constant]> {
    match &value.constant {
        Some(Constant::Array(items)) => Some(items),
        _ => None,
    }
}

fn is_null(value: &Emitted) -> bool {
    value.constant == Some(Constant::Null)
}
