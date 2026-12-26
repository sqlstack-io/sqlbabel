//! Keep mixed JSON element types when translating closed array projections.

use serde_json::Value;
use sqlbabel_blocks::arrays::main::json_array_flatten::json_array_flatten;
use sqlbabel_blocks::arrays::main::json_array_remove_at::json_array_remove_at;
use sqlbabel_blocks::arrays::main::json_array_reverse::json_array_reverse;
use sqlbabel_blocks::arrays::main::json_array_slice::json_array_slice;
use sqlbabel_blocks::arrays::main::json_to_array::json_to_array;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::semi_structured::main::json_decimal::json_decimal;
use sqlbabel_blocks::variants::main::json_array_cat::json_array_cat;
use sqlbabel_blocks::variants::main::json_array_compact::json_array_compact;
use sqlbabel_blocks::variants::main::json_array_construct::json_array_construct;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::string_literal;
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::json_containers::{checked, checked_integer};
use crate::duckdb::conversion::_helpers::databricks::json_types::{site, supported};
use crate::duckdb::conversion::_helpers::databricks::moments::{formula, matches_formula};
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::databricks::variance::bounded_integer;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::tree::outside;
use crate::duckdb::conversion::constants::MAX_ARRAY_SIZE;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

const TO_JSON: &str = "to_json";

fn invalid() -> Refusal {
    outside(
        "json",
        "expected a validated array with the original element and null guards".to_owned(),
    )
}

/// Encode individual elements as strings so JSON null survives array operations.
fn elements(value: &Value) -> Result<String, Refusal> {
    let array = value.as_array().ok_or_else(invalid)?;
    let items = array
        .iter()
        .map(|v| string_literal(&v.to_string()))
        .collect::<Vec<_>>();
    Ok(format!(
        "CAST(ARRAY({}) AS ARRAY<STRING>)",
        items.join(", ")
    ))
}

fn render(array: &str) -> String {
    format!("CONCAT('[', ARRAY_JOIN({array}, ','), ']')")
}

fn whole(cast: &Value) -> Result<(String, i64), Refusal> {
    let n = integer(&cast["this"]).ok_or_else(invalid)?;
    let DuckdbType::Decimal {
        precision,
        scale: 0,
    } = target_type(&cast["to"])?
    else {
        return Err(invalid());
    };
    if n.unsigned_abs().to_string().len() > usize::from(precision) {
        return Err(invalid());
    }
    Ok((format!("CAST({n} AS DECIMAL({precision},0))"), n))
}

fn endpoint(arg: &Value) -> Result<(String, i64), Refusal> {
    let value = &arg["named_argument"]["value"]["cast"]["this"]["cast"]["this"];
    let (sql, n) = if let Some(negative) = value.pointer("/paren/this/neg/this/cast") {
        let (sql, n) = whole(negative)?;
        (format!("(-{sql})"), -n)
    } else {
        whole(&value["cast"])?
    };
    Ok((format!("CAST({sql} AS BIGINT)"), n))
}

fn bounded_decimal(precision: u8, scale: u8) -> bool {
    const WHOLE_DIGITS: u8 = 9;
    const FRACTION_DIGITS: u8 = 5;
    (1..=FRACTION_DIGITS).contains(&scale) && precision - scale <= WHOLE_DIGITS
}

fn appended_value(
    node: &Value,
    input: &DatabricksInput,
    relation: &str,
) -> Result<(String, String), Refusal> {
    let arg = &node["function"]["args"][0];
    if let Ok(text) = literal(arg)
        && text.starts_with('{')
        && supported(text, false)
    {
        return Ok((
            format!("json('{}')", text.replace('\'', "''")),
            string_literal(text),
        ));
    }
    if let Some(cast) = arg.pointer("/cast/this/cast") {
        let (sql, n) = whole(cast)?;
        return Ok((format!("json(CAST({sql} AS VARCHAR))"), format!("'{n}'")));
    }
    for boolean in ["TRUE", "FALSE"] {
        let sql = format!("to_json({boolean})");
        if matches_formula(node, &sql)? {
            return Ok((sql, format!("'{}'", boolean.to_ascii_lowercase())));
        }
    }
    let log = ProvenanceLog::default();
    for (key, ty) in &input.columns {
        let col = format!(r#""{relation}"."{key}""#);
        let x = format!("`{relation}`.`{key}`");
        match ty {
            DuckdbType::Varchar if matches_formula(node, &format!("to_json({col})"))? => {
                let (_, values) = input
                    .text_values
                    .iter()
                    .find(|(k, _)| k == key)
                    .ok_or_else(invalid)?;
                let (_, rows) = input.cast_values.first().ok_or_else(invalid)?;
                if values.len() != rows.len()
                    || values.iter().any(|v| v.chars().any(char::is_control))
                {
                    return Err(invalid());
                }
                return Ok((
                    format!("to_json({col})"),
                    format!("SUBSTRING(TO_JSON(ARRAY({x})), 2, LENGTH(TO_JSON(ARRAY({x}))) - 2)"),
                ));
            }
            DuckdbType::Decimal { precision, scale } if bounded_decimal(*precision, *scale) => {
                let sql = json_decimal(&col, (*precision, *scale), &log);
                if let Some(tag) = site(node)
                    && matches_formula(node, &sql.replace("#?", tag))?
                    && input
                        .cast_values
                        .iter()
                        .any(|(k, vs)| k == key && vs.iter().all(Option::is_some))
                {
                    return Ok((sql, format!("RTRIM('.', RTRIM('0', CAST({x} AS STRING)))")));
                }
            }
            _ => {}
        }
    }
    Err(invalid())
}

/// TO_ARRAY propagates SQL NULL before the singleton constructor checks its element.
pub(super) fn singleton(expr: &Value, input: &DatabricksInput) -> Result<String, Refusal> {
    let (relation, _) = input.relation.as_ref().ok_or_else(invalid)?;
    let log = ProvenanceLog::default();
    for (key, ty) in &input.columns {
        let col = format!(r#""{relation}"."{key}""#);
        let x = format!("`{relation}`.`{key}`");
        let (item, array) = match ty {
            DuckdbType::Varchar => {
                let Some((_, values)) = input.text_values.iter().find(|(k, _)| k == key) else {
                    continue;
                };
                if values.iter().any(|v| v.chars().any(char::is_control)) {
                    continue;
                }
                (format!("to_json({col})"), format!("TO_JSON(ARRAY({x}))"))
            }
            DuckdbType::Decimal { precision, scale } if bounded_decimal(*precision, *scale) => {
                let item = json_decimal(&col, (*precision, *scale), &log);
                (
                    item,
                    format!("CONCAT('[', RTRIM('.', RTRIM('0', CAST({x} AS STRING))), ']')"),
                )
            }
            _ => continue,
        };
        let wrapped = json_array_construct(&[item], false, &log);
        let expected = identify_raises(&format!(
            "(CASE WHEN {col} IS NULL THEN NULL ELSE {wrapped} END)"
        ))
        .0;
        if matches_formula(expr, &expected)? {
            return Ok(format!("CASE WHEN {x} IS NULL THEN NULL ELSE {array} END"));
        }
    }
    Err(invalid())
}

/// The JSON text of a one-element array's element and the condition under which Snowflake keeps it undefined: a checked integer read, a JSON column whose texts Databricks keeps as written, a boolean or text column, or a whole number or plain text literal.
fn element(
    item: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<(String, String), Refusal> {
    if let Some(sql) = checked_integer(item, input, log)? {
        return Ok((sql.clone(), format!("{sql} IS NULL")));
    }
    if let Some(cast) = item.pointer("/function/args/0/cast/this/cast")
        && matches_formula(item, &format!("json(CAST({} AS VARCHAR))", whole(cast)?.0))?
    {
        return Ok((format!("'{}'", whole(cast)?.1), "FALSE".to_owned()));
    }
    if let Ok(text) = literal(&item["function"]["args"][0])
        && text
            .chars()
            .all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '\\') || c == ' ')
        && matches_formula(item, &format!("to_json({})", string_literal(text)))?
    {
        return Ok((string_literal(&format!("\"{text}\"")), "FALSE".to_owned()));
    }
    let (relation, _) = input.relation.as_ref().ok_or_else(invalid)?;
    for (key, ty) in &input.columns {
        let col = format!(r#""{relation}"."{key}""#);
        let x = format!("`{relation}`.`{key}`");
        if let Some(tag) = site(item)
            && *ty == DuckdbType::Varchar
            && matches_formula(item, &checked(tag, &col))?
        {
            let (_, values) = input
                .text_values
                .iter()
                .find(|(k, _)| k == key)
                .ok_or_else(invalid)?;
            if !values.iter().all(|v| written_json(v)) {
                return Err(invalid());
            }
            return Ok((x.clone(), format!("{x} IS NULL")));
        }
        if !matches_formula(item, &format!("to_json({col})"))? {
            continue;
        }
        let text = match ty {
            DuckdbType::Boolean => {
                format!("CASE WHEN {x} THEN 'true' WHEN NOT {x} THEN 'false' END")
            }
            DuckdbType::Varchar => {
                let (_, values) = input
                    .text_values
                    .iter()
                    .find(|(k, _)| k == key)
                    .ok_or_else(invalid)?;
                if values.iter().any(|v| v.chars().any(char::is_control)) {
                    return Err(invalid());
                }
                format!("SUBSTRING(TO_JSON(ARRAY({x})), 2, LENGTH(TO_JSON(ARRAY({x}))) - 2)")
            }
            _ => return Err(invalid()),
        };
        return Ok((text, format!("{x} IS NULL")));
    }
    Err(invalid())
}

/// Whether Snowflake writes the parsed `text` back unchanged: compact arrays and scalars of strings without escapes, whole numbers, booleans and null, with no objects whose key order could change.
fn written_json(text: &str) -> bool {
    fn plain(value: &Value) -> bool {
        match value {
            Value::Array(items) => items.iter().all(plain),
            Value::Number(n) => n.is_i64(),
            Value::String(s) => s
                .chars()
                .all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '\\') || c == ' '),
            Value::Bool(_) | Value::Null => true,
            Value::Object(_) => false,
        }
    }
    supported(text, false)
        && serde_json::from_str::<Value>(text).is_ok_and(|v| plain(&v) && v.to_string() == text)
}

/// A one-element ARRAY_CONSTRUCT: the tag of its undefined-element raise, the element's JSON text, and when Snowflake keeps the element undefined.
fn single(
    expr: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<(String, String, String), Refusal> {
    const ITEM: &str =
        "/subscript/this/function/args/0/array/expressions/0/array/expressions/0/cast/this";
    let item = expr.pointer(ITEM).ok_or_else(invalid)?;
    let raised = serde_json::to_string(expr).map_err(|_| invalid())?;
    let (_, tagged) = raised.split_once("json_fidelity#").ok_or_else(invalid)?;
    let id = tagged.get(..12).ok_or_else(invalid)?;
    if !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    let mut shape = expr.clone();
    *shape.pointer_mut(ITEM).ok_or_else(invalid)? = formula("x")?;
    let (expected, ids) = identify_raises(&json_array_construct(&["x".to_owned()], false, log));
    let [placeholder] = ids.as_slice() else {
        return Err(invalid());
    };
    if !matches_formula(&shape, &expected.replace(placeholder.as_str(), id))? {
        return Err(invalid());
    }
    let (text, undefined) = element(item, input, log)?;
    Ok((id.to_owned(), text, undefined))
}

fn undefined_raise(id: &str) -> String {
    format!(
        "CAST(RAISE_ERROR('json_fidelity#{id}: an array element Snowflake keeps as undefined') AS STRING)"
    )
}

/// ARRAY_CONSTRUCT of one element raises where Snowflake keeps a SQL NULL element undefined.
pub(super) fn constructed(
    expr: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let (id, text, undefined) = single(expr, input, log)?;
    Ok(format!(
        "CASE WHEN {undefined} THEN {} ELSE CONCAT('[', {text}, ']') END",
        undefined_raise(&id)
    ))
}

/// The JSON pointer, below `path`, of the first node under `node` that `hit` accepts, parents before children.
fn find(node: &Value, path: String, hit: &dyn Fn(&Value) -> bool) -> Option<String> {
    if hit(node) {
        return Some(path);
    }
    match node {
        Value::Object(fields) => fields.iter().find_map(|(k, v)| {
            find(
                v,
                format!("{path}/{}", k.replace('~', "~0").replace('/', "~1")),
                hit,
            )
        }),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .find_map(|(i, v)| find(v, format!("{path}/{i}"), hit)),
        _ => None,
    }
}

fn is_single(node: &Value) -> bool {
    node.pointer("/subscript/this/function/args/0/array/expressions/0/array")
        .is_some()
        && node.to_string().contains("json_fidelity#")
}

/// A whole-number count bounded so the repeated array stays small: a literal or a closed column.
fn count(node: &Value, input: &DatabricksInput) -> Result<String, Refusal> {
    let value = &node["cast"]["this"];
    if let Some(cast) = value.get("cast") {
        let (_, n) = whole(cast)?;
        if n.unsigned_abs() > MAX_ARRAY_SIZE / 4 {
            return Err(invalid());
        }
        return Ok(format!("{n}L"));
    }
    let key = bounded_integer(&value["column"], input)?;
    let (_, rows) = input
        .cast_values
        .iter()
        .find(|(k, _)| *k == key)
        .ok_or_else(invalid)?;
    if !rows
        .iter()
        .flatten()
        .all(|n| n.abs() <= (MAX_ARRAY_SIZE / 4) as f64)
    {
        return Err(invalid());
    }
    let (relation, _) = input.relation.as_ref().ok_or_else(invalid)?;
    Ok(format!("CAST(`{relation}`.`{key}` AS BIGINT)"))
}

/// ARRAY_REPEAT of one element: an element Snowflake keeps undefined raises only when the count is positive.
pub(super) fn repeated(
    expr: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    const COUNT: &str = "/subscript/this/function/args/0/array/expressions/0";
    let at = find(expr, String::new(), &is_single).ok_or_else(invalid)?;
    let (id, text, undefined) = single(expr.pointer(&at).ok_or_else(invalid)?, input, log)?;
    let n = count(expr.pointer(COUNT).ok_or_else(invalid)?, input)?;
    let mut shape = expr.clone();
    *shape.pointer_mut(&at).ok_or_else(invalid)? = formula("s")?;
    *shape.pointer_mut(COUNT).ok_or_else(invalid)? = formula("c")?;
    let expected = "list_transform([c], lambda n: CASE WHEN n IS NULL THEN NULL WHEN n <= 0 THEN CAST('[]' AS JSON) ELSE to_json(repeat(json_extract(s, '$[*]'), n)) END)[1]";
    if !matches_formula(&shape, expected)? {
        return Err(invalid());
    }
    Ok(format!(
        "CASE WHEN {n} IS NULL THEN NULL WHEN {n} <= 0 THEN '[]' WHEN {undefined} THEN {} ELSE CONCAT('[', ARRAY_JOIN(ARRAY_REPEAT({text}, CAST({n} AS INT)), ','), ']') END",
        undefined_raise(&id)
    ))
}

/// ARRAY_SIZE of ARRAY_REPEAT of one element: the count, at least zero, whatever the element.
pub(super) fn repeated_size(
    expr: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let bigint = |node: &Value| {
        node.get("cast").is_some_and(|c| {
            target_type(&c["to"]).is_ok_and(|t| t == DuckdbType::Signed { bits: 64 })
        })
    };
    let counted = |node: &Value| {
        scalar(&node["function"]).is_ok_and(|(op, args)| {
            op == TO_JSON
                && matches!(args, [one] if one["array"]["expressions"].as_array().is_some_and(|e| e.len() == 1))
        })
    };
    let at = find(expr, String::new(), &bigint).ok_or_else(invalid)?;
    let wrap = find(expr, String::new(), &counted).ok_or_else(invalid)?;
    let item_at = format!("{wrap}/function/args/0/array/expressions/0/cast/this");
    element(expr.pointer(&item_at).ok_or_else(invalid)?, input, log)?;
    let n = count(expr.pointer(&at).ok_or_else(invalid)?, input)?;
    let mut shape = expr.clone();
    *shape.pointer_mut(&item_at).ok_or_else(invalid)? = formula("x")?;
    *shape.pointer_mut(&at).ok_or_else(invalid)? = formula("c")?;
    let expected = "list_transform([(c, CAST(to_json([CAST(x AS JSON)]) AS JSON))], lambda args: CAST(CASE WHEN args[1] IS NOT NULL THEN greatest(args[1], 0) * json_array_length(args[2]) END AS DECIMAL(9,0)))[1]";
    if !matches_formula(&shape, expected)? {
        return Err(invalid());
    }
    Ok(format!(
        "CAST(CASE WHEN {n} IS NOT NULL THEN GREATEST({n}, 0L) END AS DECIMAL(9,0))"
    ))
}

/// The closed JSON array column the reader's ARRAY_CAT reads after `left`, whose node is at the JSON pointer `at` and written as `s` in `left`, with the whole expression the reader's `wrap` of that ARRAY_CAT: the column and its array texts, each as Databricks writes it.
fn cat_before_column<'a>(
    expr: &Value,
    (at, left, wrap): (&str, &str, fn(&str) -> String),
    input: &'a DatabricksInput,
    log: &ProvenanceLog,
) -> Result<(String, &'a [String]), Refusal> {
    let (relation, _) = input.relation.as_ref().ok_or_else(invalid)?;
    let raised = expr.to_string();
    let (_, tagged) = raised.split_once("sqlbabel:100098#").ok_or_else(invalid)?;
    let id = tagged.get(..12).ok_or_else(invalid)?;
    let (cat, ids) = identify_raises(&json_array_cat((left, "b"), log));
    let [placeholder] = ids.as_slice() else {
        return Err(invalid());
    };
    let expected = wrap(&cat.replace(placeholder.as_str(), id));
    for (key, values) in &input.text_values {
        let col = format!(r#""{relation}"."{key}""#);
        let read = |node: &Value| {
            site(node)
                .is_some_and(|tag| matches_formula(node, &checked(tag, &col)).unwrap_or(false))
        };
        let Some(right) = find(expr, String::new(), &read) else {
            continue;
        };
        let mut shape = expr.clone();
        *shape.pointer_mut(at).ok_or_else(invalid)? = formula("s")?;
        *shape.pointer_mut(&right).ok_or_else(invalid)? = formula("b")?;
        if !matches_formula(&shape, &expected)?
            || !input.columns.contains(&(key.clone(), DuckdbType::Varchar))
            || !values.iter().all(|v| written_json(v) && v.starts_with('['))
        {
            return Err(invalid());
        }
        return Ok((format!("`{relation}`.`{key}`"), values.as_slice()));
    }
    Err(invalid())
}

fn size_of(array: &str) -> String {
    format!(
        "list_transform([{array}], lambda a: (CASE WHEN json_type(a) = 'ARRAY' THEN CAST(json_array_length(a) AS DECIMAL(9,0)) END))[1]"
    )
}

/// ARRAY_PREPEND of one element to a closed JSON array column: the element's undefined raise comes before the array's NULL check, as the reader evaluates both arguments first.
pub(super) fn prepended(
    expr: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let at = find(expr, String::new(), &is_single).ok_or_else(invalid)?;
    let (id, text, undefined) = single(expr.pointer(&at).ok_or_else(invalid)?, input, log)?;
    let (x, values) = cat_before_column(expr, (&at, "s", str::to_owned), input, log)?;
    let mut cases = format!(
        "CASE WHEN {undefined} THEN {} WHEN {x} IS NULL THEN NULL",
        undefined_raise(&id)
    );
    for v in values {
        let rest = &v[1..v.len() - 1];
        let joined = if rest.is_empty() {
            format!("CONCAT('[', {text}, ']')")
        } else {
            format!(
                "CONCAT('[', {text}, {})",
                string_literal(&format!(",{rest}]"))
            )
        };
        cases.push_str(&format!(" WHEN {x} = {} THEN {joined}", string_literal(v)));
    }
    Ok(format!("{cases} END"))
}

/// ARRAY_SIZE of ARRAY_PREPEND of one element to a closed JSON array column: one more than the array's size, since the element counts even when undefined.
pub(super) fn prepended_size(
    expr: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let counted = |node: &Value| {
        scalar(&node["function"]).is_ok_and(|(op, args)| {
            op == TO_JSON
                && matches!(args, [one] if one["array"]["expressions"].as_array().is_some_and(|e| e.len() == 1))
        })
    };
    let wrap = find(expr, String::new(), &counted).ok_or_else(invalid)?;
    let item_at = format!("{wrap}/function/args/0/array/expressions/0/cast/this");
    element(expr.pointer(&item_at).ok_or_else(invalid)?, input, log)?;
    let left = "CAST(to_json([CAST(s AS JSON)]) AS JSON)";
    let (x, values) = cat_before_column(expr, (&item_at, left, size_of), input, log)?;
    let mut cases = format!("CASE {x}");
    for v in values {
        let items = serde_json::from_str::<Vec<Value>>(v)
            .map_err(|_| invalid())?
            .len();
        cases.push_str(&format!(
            " WHEN {} THEN CAST({} AS DECIMAL(9,0))",
            string_literal(v),
            items + 1
        ));
    }
    Ok(format!("{cases} END"))
}

/// Keep each value as JSON text. A common array element type would coerce mixed scalars.
pub(super) fn appended(expr: &Value, input: &DatabricksInput) -> Result<String, Refusal> {
    let (relation, _) = input.relation.as_ref().ok_or_else(invalid)?;
    fn args(node: &Value) -> Option<&Vec<Value>> {
        node.pointer("/subscript/this/function/args/0/array/expressions/0/function/args")
            .and_then(Value::as_array)
    }
    let outer = args(expr).ok_or_else(invalid)?;
    let (pair, slice) = match outer.as_slice() {
        [base, start, stop] => (
            args(&base["named_argument"]["value"]["cast"]["this"]).ok_or_else(invalid)?,
            Some((endpoint(start)?, endpoint(stop)?)),
        ),
        _ => (outer, None),
    };
    let [base, single] = pair.as_slice() else {
        return Err(invalid());
    };
    let value = single.pointer("/named_argument/value/cast/this/subscript/this/function/args/0/array/expressions/0/array/expressions/0/cast/this").ok_or_else(invalid)?;
    let (item, target) = appended_value(value, input, relation)?;
    let log = ProvenanceLog::default();
    let rhs = json_array_construct(&[item], false, &log);
    let tag = site(base).ok_or_else(invalid)?;
    for (key, values) in &input.text_values {
        let lhs = checked(tag, &format!(r#""{relation}"."{key}""#));
        let mut expected = identify_raises(&json_array_cat((&lhs, &rhs), &log)).0;
        if let Some(((lo, _), (hi, _))) = &slice {
            expected = identify_raises(&json_array_slice((&expected, lo, hi), &log)).0;
        }
        if !matches_formula(expr, &expected)? {
            continue;
        }
        if values.is_empty() || !input.columns.contains(&(key.clone(), DuckdbType::Varchar)) {
            return Err(invalid());
        }
        let mut cases = format!("CASE `{relation}`.`{key}`");
        for text in values {
            if !supported(text, false) {
                return Err(invalid());
            }
            let array: Value = serde_json::from_str(text).map_err(|_| invalid())?;
            let mut items = format!("ARRAY_APPEND({}, {target})", elements(&array)?);
            if let Some(((_, lo), (_, hi))) = &slice {
                let len = array.as_array().ok_or_else(invalid)?.len() as i64 + 1;
                let bound = |i: i64| if i < 0 { (len + i).max(0) } else { i.min(len) };
                items = format!(
                    "SLICE({items}, {}, {})",
                    bound(*lo) + 1,
                    (bound(*hi) - bound(*lo)).max(0)
                );
            }
            cases.push_str(&format!(
                " WHEN {} THEN {}",
                string_literal(text),
                render(&items)
            ));
        }
        return Ok(format!("{cases} END"));
    }
    Err(invalid())
}

/// A negative offset counts from the end. Filtering zero-based indices clamps slice bounds naturally.
fn indexed(expr: &Value, checked: &str, input: &DatabricksInput) -> Result<String, Refusal> {
    let (relation, _) = input.relation.as_ref().ok_or_else(invalid)?;
    let log = ProvenanceLog::default();
    let source = |key: &str| format!("CAST(\"{relation}\".\"{key}\" AS BIGINT)");
    let target = |key: &str| format!("`{relation}`.`{key}`");
    let offset =
        |key: &str| format!("CASE WHEN {key} < 0 THEN SIZE(@items@) + {key} ELSE {key} END");
    let (condition, guard) = match input.int_decimals.as_slice() {
        [key] => {
            let expected = identify_raises(&json_array_remove_at(checked, &source(key), &log)).0;
            if !matches_formula(expr, &expected)? {
                return Err(invalid());
            }
            let p = target(key);
            (format!("i <> {}", offset(&p)), format!("{p} IS NOT NULL"))
        }
        [first, last] => {
            let expected = identify_raises(&json_array_slice(
                (checked, &source(first), &source(last)),
                &log,
            ))
            .0;
            if !matches_formula(expr, &expected)? {
                return Err(invalid());
            }
            let (a, b) = (target(first), target(last));
            (
                format!("i >= {} AND i < {}", offset(&a), offset(&b)),
                format!("{a} IS NOT NULL AND {b} IS NOT NULL"),
            )
        }
        _ => return Err(invalid()),
    };
    Ok(format!(
        "CASE WHEN {guard} THEN {} END",
        render(&format!("FILTER(@items@, (e, i) -> {condition})"))
    ))
}

pub(super) fn array_projection(
    expr: &Value,
    checked: &str,
    (x, values): (&str, &[String]),
    input: &DatabricksInput,
) -> Result<(String, DuckdbType), Refusal> {
    let log = ProvenanceLog::default();
    let keep = matches_formula(expr, &json_to_array(checked, &log))?;
    let reverse = matches_formula(expr, &json_array_reverse(checked, &log))?;
    let compact = matches_formula(expr, &identify_raises(&json_array_compact(checked, &log)).0)?;
    let (flatten, ids) = identify_raises(&json_array_flatten(checked, &log));
    let filter = if !keep && !reverse && !compact && !matches_formula(expr, &flatten)? {
        Some(indexed(expr, checked, input)?)
    } else {
        None
    };
    let mut cases: Vec<String> = Vec::new();
    for text in values {
        let value = serde_json::from_str::<Value>(text).map_err(|_| invalid())?;
        if !serde_json::to_string(&value).is_ok_and(|encoded| encoded == *text)
            || text.contains(['\\', '\u{7f}'])
        {
            return Err(invalid());
        }
        let sql = if let Some(filter) = &filter {
            filter.replace("@items@", &elements(&value)?)
        } else if (keep || reverse) && !value.is_array() {
            if value.is_null() {
                continue;
            }
            format!("CONCAT('[', {x}, ']')")
        } else if keep {
            x.to_owned()
        } else if reverse {
            render(&format!("REVERSE({})", elements(&value)?))
        } else if compact {
            render(&format!("FILTER({}, e -> e <> 'null')", elements(&value)?))
        } else {
            let items = value.as_array().ok_or_else(invalid)?;
            if items.is_empty() {
                x.to_owned()
            } else if items.iter().all(Value::is_array) {
                let arrays = items.iter().map(elements).collect::<Result<Vec<_>, _>>()?;
                render(&format!("FLATTEN(ARRAY({}))", arrays.join(", ")))
            } else {
                let [_, id] = ids.as_slice() else {
                    return Err(invalid());
                };
                format!(
                    "CAST(RAISE_ERROR('sqlbabel:100107#{id}: Not an array: element of the array is not an array') AS STRING)"
                )
            }
        };
        cases.push(format!("WHEN {} THEN {sql}", string_literal(text)));
    }
    let sql = if cases.is_empty() {
        "CAST(NULL AS STRING)".to_owned()
    } else {
        format!("CASE {x} {} ELSE CAST(NULL AS STRING) END", cases.join(" "))
    };
    Ok((sql, DuckdbType::Json))
}
