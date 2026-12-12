//! ARRAY values as DuckDB lists: literals, subscripts, the array functions, and the result column BigQuery writes.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{coerced, expression};
use crate::bigquery::conversion::_helpers::expressions::literals::float;
use crate::bigquery::conversion::_helpers::expressions::operators::may_be_nan;
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::functions::json::json_subscript;
use crate::bigquery::conversion::_helpers::functions::strings::{pairs, unhexed};
use crate::bigquery::conversion::_helpers::functions::structs::field_at;
use crate::bigquery::conversion::_helpers::support::guards::{
    conditions, guarded, part, quoted_text, typed,
};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, list, node_kind, outside, refused_function, understood,
};
use crate::bigquery::conversion::constants::{
    ARRAY_EMPTY_ERRORS, ARRAY_INDEX_OVERFLOW_ERROR, ARRAY_INDEX_UNDERFLOW_ERROR,
    ARRAY_NULL_ELEMENT_ERROR, ARRAY_RULE, ASCII_VALUE_ERROR, CODE_POINT_ERROR, DOUBLE_ZERO,
    FLOAT_SERIES_ERROR, FLOAT_SERIES_LIMIT, GENERATE_ARRAY_INFINITE_ERROR,
    GENERATE_ARRAY_NAN_ERROR, GENERATE_ARRAY_STEP_ERROR, RANGE_BUCKET_NAN_ERROR,
    RANGE_BUCKET_NULL_ERROR, RANGE_BUCKET_ORDER_ERROR, STRUCT_RULE,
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
            | "GENERATE_DATE_ARRAY"
            | "GENERATE_TIMESTAMP_ARRAY"
            | "RANGE_BUCKET"
            | "CODE_POINTS_TO_STRING"
            | "CODE_POINTS_TO_BYTES"
            | "TO_CODE_POINTS"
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
        if matches!(name, "GENERATE_DATE_ARRAY" | "GENERATE_TIMESTAMP_ARRAY") {
            return temporal_series(name, values).ok_or_else(mismatch);
        }
        if matches!(name, "RANGE_BUCKET") {
            return range_bucket(values).ok_or_else(mismatch);
        }
        if matches!(
            name,
            "CODE_POINTS_TO_STRING" | "CODE_POINTS_TO_BYTES" | "TO_CODE_POINTS"
        ) {
            return code_points(name, values).ok_or_else(mismatch);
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
                if matches!(element, BigqueryType::String | BigqueryType::Bytes)
                    && (delimiter.data_type == element || is_null(delimiter)) =>
            {
                if is_null(delimiter) || null_text.iter().any(is_null) {
                    return Ok(null_of(element));
                }
                let items = match null_text {
                    [] => x.clone(),
                    [text] if text.constant.is_some() && text.data_type == element => {
                        format!("list_transform({x}, lambda e: coalesce(e, {}))", text.sql)
                    }
                    _ => return Err(mismatch()),
                };
                Ok(typed(joined(&items, delimiter, element), element))
            }
            _ => Err(mismatch()),
        }
    })
}

/// `array[OFFSET(i)]`, `[ORDINAL(i)]`, their `SAFE_` forms, and `array[i]`, which reads as OFFSET.
pub(crate) fn subscript(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "subscript", &["this", "index"])?;
    let array = expression(field(node, "this"), site)?;
    let (wrapper, index, bare) = match node_kind(field(node, "index")) {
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
            (
                field(call, "name").as_str().unwrap_or_default(),
                index,
                false,
            )
        }
        _ => ("OFFSET", field(node, "index"), true),
    };
    let index = expression(index, site)?;
    if let BigqueryType::Struct(shape) = array.data_type {
        let first = i64::from(matches!(wrapper, "ORDINAL" | "SAFE_ORDINAL"));
        let position = match (bare, index.constant.as_ref()) {
            (false, Some(Constant::Int(value))) => match usize::try_from(value - first) {
                Ok(position) if position < shape.fields.len() => Some(position),
                Ok(_) | Err(_) => None,
            },
            _ => None,
        };
        let Some(position) = position else {
            return Err(outside(
                "subscript",
                "BigQuery reads a STRUCT field only at a literal position within it".to_owned(),
            ));
        };
        let _rule = site.log.rule(STRUCT_RULE);
        return Ok(field_at(&array, position));
    }
    if array.data_type == BigqueryType::Json && bare {
        return json_subscript(&array, &index, site);
    }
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
    if values
        .iter()
        .any(|value| value.data_type == BigqueryType::Float64)
    {
        return float_series(values);
    }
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

/// `GENERATE_ARRAY` of FLOAT64 bounds and step: BigQuery adds the step to each element in turn, as a recursive CTE adds it in DuckDB, until an element passes the end or overflows. It raises BigQuery's errors for a step of 0 or infinite and for NaN, and fails closed beyond a length BigQuery's limit is not known for.
fn float_series(values: &[Emitted]) -> Option<Emitted> {
    if !values.iter().all(|value| {
        matches!(
            value.data_type,
            BigqueryType::Int64 | BigqueryType::Float64 | BigqueryType::Null
        )
    }) {
        return None;
    }
    let one = float(1.0);
    let (start, end, step) = match values {
        [start, end] => (start, end, &one),
        [start, end, step] => (start, end, step),
        _ => return None,
    };
    if values.iter().any(is_null) {
        return Some(null_of(BigqueryType::ArrayFloat64));
    }
    let [x, y, z] = [start, end, step].map(|value| coerced(value, BigqueryType::Float64));
    let (a, b, c) = (&x.sql, &y.sql, &z.sql);
    let error = quoted_text(FLOAT_SERIES_ERROR);
    let series = format!(
        "(SELECT CASE WHEN count(*) > {FLOAT_SERIES_LIMIT} THEN error({error}) ELSE coalesce(list(v ORDER BY k), CAST([] AS DOUBLE[])) END \
         FROM (WITH RECURSIVE s(k, v) AS (SELECT 0, {a} WHERE {a} = {b} OR (CASE WHEN {c} > 0 THEN {a} < {b} ELSE {a} > {b} END) \
         UNION ALL SELECT k + 1, v + {c} FROM s WHERE k < {FLOAT_SERIES_LIMIT} AND isfinite(v + {c}) AND (CASE WHEN {c} > 0 THEN v + {c} <= {b} ELSE v + {c} >= {b} END)) \
         SELECT k, v FROM s))"
    );
    let present: Vec<Option<String>> = [&x, &y, &z]
        .iter()
        .map(|value| part(value, |_| true, format!("{} IS NOT NULL", value.sql)))
        .collect();
    let known = |value: &Emitted, test: &dyn Fn(f64) -> bool, sql: String| match &value.constant {
        Some(Constant::Float(number)) => test(*number).then(String::new),
        Some(Constant::Int(number)) => test(*number as f64).then(String::new),
        _ => Some(sql),
    };
    let zero = known(&z, &|number| number == DOUBLE_ZERO, format!("{c} = 0"));
    let nan: Vec<String> = [&x, &y, &z]
        .iter()
        .filter_map(|value| {
            known(
                value,
                &|number| number.is_nan(),
                format!("isnan({})", value.sql),
            )
        })
        .collect();
    let nan = match nan.iter().any(String::is_empty) {
        true => Some(String::new()),
        false if nan.is_empty() => None,
        false => Some(format!("({})", nan.join(" OR "))),
    };
    let infinite = known(&z, &|number| number.is_infinite(), format!("isinf({c})"));
    let check = |test: Option<String>| {
        let mut parts = present.clone();
        parts.push(test);
        conditions(parts)
    };
    let nulls: Vec<String> = [&x, &y, &z]
        .iter()
        .filter(|value| value.constant.is_none())
        .map(|value| format!("{} IS NULL", value.sql))
        .collect();
    let result = match nulls.is_empty() {
        true => series,
        false => format!(
            "(CASE WHEN {} THEN CAST(NULL AS DOUBLE[]) ELSE {series} END)",
            nulls.join(" OR ")
        ),
    };
    Some(guarded(
        vec![
            (check(zero), GENERATE_ARRAY_STEP_ERROR),
            (check(nan), GENERATE_ARRAY_NAN_ERROR),
            (check(infinite), GENERATE_ARRAY_INFINITE_ERROR),
        ],
        result,
        BigqueryType::ArrayFloat64,
        false,
    ))
}

/// The elements of the list `items` joined by `delimiter`, NULL elements skipped as BigQuery's ARRAY_TO_STRING skips them. BYTES are joined as hex digits; a delimiter conversion does not know is written before every element and cut from the front, since DuckDB's join takes only a constant.
fn joined(items: &str, delimiter: &Emitted, element: BigqueryType) -> String {
    let d = &delimiter.sql;
    match (element, &delimiter.constant) {
        (BigqueryType::String, Some(_)) => format!("array_to_string({items}, {d})"),
        (BigqueryType::String, _) => format!(
            "substr(array_to_string(list_transform({items}, lambda e: {d} || e), ''), length({d}) + 1)"
        ),
        (_, Some(Constant::Bytes(bytes))) => unhexed(format!(
            "array_to_string(list_transform({items}, lambda e: hex(e)), '{}')",
            bytes
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<String>()
        )),
        _ => unhexed(format!(
            "substr(array_to_string(list_transform({items}, lambda e: hex({d}) || hex(e)), ''), length(hex({d})) + 1)"
        )),
    }
}

/// GENERATE_DATE_ARRAY and GENERATE_TIMESTAMP_ARRAY with a step conversion knows. DuckDB's series adds the step to each element in turn as BigQuery does, so a month step clamps from the day each element reached.
fn temporal_series(name: &str, values: &[Emitted]) -> Option<Emitted> {
    let (bound, array) = match name {
        "GENERATE_DATE_ARRAY" => (BigqueryType::Date, BigqueryType::ArrayDate),
        _ => (BigqueryType::Timestamp, BigqueryType::ArrayTimestamp),
    };
    let (start, end, step) = match values {
        [start, end] if bound == BigqueryType::Date => (start, end, None),
        [start, end, step] => (start, end, Some(step)),
        _ => return None,
    };
    if ![start, end]
        .iter()
        .all(|value| value.data_type == bound || is_null(value))
    {
        return None;
    }
    let (interval, zero) = match step.map(|step| &step.constant) {
        None => ("INTERVAL '1' DAY".to_owned(), false),
        Some(Some(Constant::Null)) => return Some(null_of(array)),
        Some(Some(Constant::Interval {
            months,
            days,
            micros,
        })) => match (*months, *days, *micros, bound) {
            (months, 0, 0, BigqueryType::Date) => {
                (format!("INTERVAL '{months}' MONTH"), months == 0)
            }
            (0, days, 0, _) => (format!("INTERVAL '{days}' DAY"), days == 0),
            (0, 0, micros, BigqueryType::Timestamp) => {
                (format!("INTERVAL '{micros}' MICROSECOND"), false)
            }
            _ => return None,
        },
        _ => return None,
    };
    if is_null(start) || is_null(end) {
        return Some(null_of(array));
    }
    if zero {
        let parts: Vec<Option<String>> = [start, end]
            .iter()
            .map(|bound| part(bound, |_| true, format!("{} IS NOT NULL", bound.sql)))
            .collect();
        return Some(guarded(
            vec![(conditions(parts), GENERATE_ARRAY_STEP_ERROR)],
            format!("CAST(NULL AS {})", array.duckdb_name()),
            array,
            false,
        ));
    }
    let series = format!("generate_series({}, {}, {interval})", start.sql, end.sql);
    Some(typed(
        match bound {
            BigqueryType::Date => format!("list_transform({series}, lambda d: CAST(d AS DATE))"),
            _ => series,
        },
        array,
    ))
}

/// `RANGE_BUCKET(point, array)`: how many of the array's elements are at most the point, raising as BigQuery does for a NULL or NaN element or an array out of order; a NULL or NaN point gives NULL.
fn range_bucket(values: &[Emitted]) -> Option<Emitted> {
    let [point, array] = values else {
        return None;
    };
    let element = array.data_type.array_element()?;
    if !matches!(
        element,
        BigqueryType::Int64
            | BigqueryType::Float64
            | BigqueryType::Numeric
            | BigqueryType::String
            | BigqueryType::Date
    ) || !(point.data_type == element
        || is_null(point)
        || (point.data_type == BigqueryType::Int64 && element == BigqueryType::Float64))
    {
        return None;
    }
    if is_null(point) || is_null(array) {
        return Some(null_of(BigqueryType::Int64));
    }
    let (p, a) = (&point.sql, &array.sql);
    let known: Option<Vec<f64>> = elements(array).and_then(|items| {
        items
            .iter()
            .map(|item| match item {
                Constant::Int(value) => Some(*value as f64),
                Constant::Float(value) if !value.is_nan() => Some(*value),
                _ => None,
            })
            .collect()
    });
    let mut checks = vec![(
        Some(vec![format!("list_count({a}) < len({a})")]),
        RANGE_BUCKET_NULL_ERROR,
    )];
    if element == BigqueryType::Float64 {
        checks.push((
            Some(vec![format!(
                "list_bool_or(list_transform({a}, lambda e: isnan(e)))"
            )]),
            RANGE_BUCKET_NAN_ERROR,
        ));
    }
    checks.push((
        Some(vec![format!("{a} <> list_sort({a})")]),
        RANGE_BUCKET_ORDER_ERROR,
    ));
    if known.is_some_and(|items| items.is_sorted()) {
        checks.clear();
    }
    let mut missing: Vec<String> = Vec::new();
    if point.constant.is_none() {
        missing.push(format!("{p} IS NULL"));
    }
    if may_be_nan(point) {
        missing.push(format!("isnan({p})"));
    }
    let count = format!("len(list_filter({a}, lambda e: e <= {p}))");
    let result = match missing.is_empty() {
        true => count,
        false => format!(
            "(CASE WHEN {} THEN NULL ELSE {count} END)",
            missing.join(" OR ")
        ),
    };
    Some(guarded(checks, result, BigqueryType::Int64, false))
}

/// CODE_POINTS_TO_STRING and CODE_POINTS_TO_BYTES of an ARRAY<INT64>, NULL where an element is and raising for a value BigQuery cannot write; TO_CODE_POINTS of STRING or BYTES.
fn code_points(name: &str, values: &[Emitted]) -> Option<Emitted> {
    let [x] = values else { return None };
    let s = &x.sql;
    let (input, output) = match name {
        "TO_CODE_POINTS" => match x.data_type {
            BigqueryType::String | BigqueryType::Bytes => (x.data_type, BigqueryType::ArrayInt64),
            _ => return None,
        },
        "CODE_POINTS_TO_STRING" => (BigqueryType::ArrayInt64, BigqueryType::String),
        _ => (BigqueryType::ArrayInt64, BigqueryType::Bytes),
    };
    if is_null(x) {
        return Some(null_of(output));
    }
    if x.data_type != input {
        return None;
    }
    let (invalid, message, written) = match (name, input) {
        (_, BigqueryType::String) => {
            return Some(typed(
                format!(
                    "list_transform(regexp_extract_all({s}, '(?s).'), lambda c: CAST(unicode(c) AS BIGINT))"
                ),
                output,
            ));
        }
        (_, BigqueryType::Bytes) => {
            return Some(typed(
                format!(
                    "list_transform({}, lambda h: CAST(('0x' || h) AS BIGINT))",
                    pairs(s)
                ),
                output,
            ));
        }
        ("CODE_POINTS_TO_STRING", _) => (
            "c < 0 OR c > 1114111 OR c BETWEEN 55296 AND 57343",
            CODE_POINT_ERROR,
            format!("array_to_string(list_transform({s}, lambda c: chr(CAST(c AS INTEGER))), '')"),
        ),
        _ => (
            "c NOT BETWEEN 0 AND 255",
            ASCII_VALUE_ERROR,
            unhexed(format!(
                "array_to_string(list_transform({s}, lambda c: printf('%02X', c)), '')"
            )),
        ),
    };
    Some(typed(
        format!(
            "(CASE WHEN list_bool_or(list_transform({s}, lambda c: {invalid})) THEN error({}) \
             WHEN list_count({s}) < len({s}) THEN NULL ELSE {written} END)",
            quoted_text(message)
        ),
        output,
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
