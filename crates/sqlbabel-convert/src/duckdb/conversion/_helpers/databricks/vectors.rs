//! Checked, fixed-width numeric arrays with exact half-unit components.

use serde_json::Value;
use sqlbabel_blocks::macros::constants::{
    JSON_CHECKED_V7, VARIANT_FLOAT_V1, VARIANT_FLOAT_V2, VARIANT_JSON_TEXT_V2,
};
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::variants::main::json_kind_cast::json_kind_cast;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{expression, name};
use crate::duckdb::conversion::_helpers::databricks::json_containers::checked;
use crate::duckdb::conversion::_helpers::databricks::json_types::site;
use crate::duckdb::conversion::_helpers::databricks::moments::matches_formula;
use crate::duckdb::conversion::_helpers::databricks::query::order_and_limit;
use crate::duckdb::conversion::_helpers::databricks::variant_documents::invalid;
use crate::duckdb::conversion::_helpers::support::recognition::same;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{Payload, field, list, understood};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType, Element};

const MAX_COMPONENTS: usize = 32;

fn vector(array: &str, size: usize, integer: bool) -> String {
    let (width, guard) = if integer {
        (
            "INTEGER",
            "json_type(x) IN ('BIGINT','UBIGINT') AND try_cast(x AS INTEGER) IS NOT NULL",
        )
    } else {
        (
            "FLOAT",
            "json_type(x) IN ('BIGINT','UBIGINT','DOUBLE') AND isfinite(try_cast(x AS FLOAT))",
        )
    };
    let error = raised("VECTOR requires the declared number of finite numeric elements in range");
    format!(
        "list_transform([{array}], lambda a: CASE WHEN a IS NULL THEN NULL WHEN json_type(a) = 'ARRAY' AND json_array_length(a) = {size} AND list_count(list_filter(CAST(a AS JSON[]), lambda x: {guard})) = {size} THEN CAST(CAST(a AS {width}[]) AS DOUBLE[]) ELSE {error} END)[1]"
    )
}

/// Half units are exact in both element widths. The bound also keeps the squared norm exact.
fn validate(values: &[String], size: usize, integer: bool, normalize: bool) -> Result<(), Refusal> {
    const MAX_MAGNITUDE: f64 = 65536.0;
    for text in values {
        let items: Vec<Value> = serde_json::from_str(text).map_err(|_| invalid())?;
        if items.len() != size || !serde_json::to_string(&items).is_ok_and(|sql| sql == *text) {
            return Err(invalid());
        }
        let mut nonzero = false;
        for item in items {
            let x = item.as_f64().ok_or_else(invalid)?;
            if x.abs() > MAX_MAGNITUDE
                || integer && item.as_i64().is_none()
                || !item.is_i64() && !item.to_string().ends_with(".5")
            {
                return Err(invalid());
            }
            nonzero |= x.is_normal();
        }
        if normalize && !nonzero {
            return Err(invalid());
        }
    }
    Ok(())
}

fn reduction(
    expr: &Value,
    array: &str,
    x: &str,
    values: &[String],
) -> Result<(String, DuckdbType), Refusal> {
    let size = expr["cast"]["to"]["dimension"]
        .as_u64()
        .filter(|n| (1..=MAX_COMPONENTS as u64).contains(n))
        .ok_or_else(invalid)? as usize;
    let error = raised("VECTOR accumulation requires exact half units and an exact FLOAT result");
    for integer in [false, true] {
        let input = vector(array, size, integer);
        for op in ["min", "max", "sum", "avg"] {
            let int_result = integer && !matches!(op, "avg");
            let (width, target, kind) = if int_result {
                ("INTEGER", "INT", DuckdbType::INTEGER)
            } else {
                ("FLOAT", "FLOAT", DuckdbType::Float)
            };
            let guarded = !int_result && matches!(op, "avg" | "sum");
            let term = format!("list_{op}(xs)");
            let result = if guarded {
                format!(
                    "CASE WHEN list_bool_and(list_transform(xs, lambda x: x * 2 = trunc(x * 2))) AND list_sum(list_transform(xs, lambda x: abs(x))) <= 8388608 AND {term}::FLOAT = {term} THEN {term} ELSE {error} END"
                )
            } else if matches!(op, "sum") {
                "list_sum(list_transform(xs, lambda x: x::INTEGER))".to_owned()
            } else {
                term
            };
            let expected = format!(
                "CAST(list_transform([list_filter(list({input}), lambda v: v IS NOT NULL)], lambda vs: CASE WHEN len(vs) > 0 THEN list_transform(range(1, {size} + 1), lambda i: list_transform([list_transform(vs, lambda v: v[i])], lambda xs: {result})[1]) END)[1] AS {width}[{size}])"
            );
            if !matches_formula(expr, &expected)? {
                continue;
            }
            validate(values, size, integer, false)?;
            let ty = DuckdbType::Array {
                element: Element::of(kind).ok_or_else(invalid)?,
                size: size as u32,
            };
            let mut terms: Vec<String> = Vec::new();
            for i in 0..size {
                let item = format!("FROM_JSON({x}, 'ARRAY<DOUBLE>')[{i}]");
                let value = format!("{}({item})", op.to_ascii_uppercase());
                let cast = format!("CAST({value} AS {target})");
                terms.push(if guarded {
                    format!("CASE WHEN SUM(ABS({item})) <= 8388608 AND CAST({cast} AS DOUBLE) = {value} THEN {cast} ELSE CAST(RAISE_ERROR('VECTOR accumulation requires exact half units and an exact FLOAT result') AS FLOAT) END")
                } else {
                    cast
                });
            }
            return Ok((
                format!(
                    "CASE WHEN COUNT({x}) > 0 THEN ARRAY({}) END",
                    terms.join(", ")
                ),
                ty,
            ));
        }
    }
    Err(invalid())
}

fn normalize(
    expr: &Value,
    array: &str,
    (x, values): (&str, &[String]),
    helper: &str,
) -> Result<(String, DuckdbType), Refusal> {
    let float = matches!(helper, VARIANT_FLOAT_V1 | VARIANT_FLOAT_V2).then_some(helper);
    if helper == VARIANT_JSON_TEXT_V2 {
        return truncated(expr, array, (x, values));
    }
    let zero = raised("VECTOR_NORMALIZE requires a nonzero norm");
    let tag = site(expr).ok_or_else(invalid)?;
    let size = declared_size(expr)?;
    for integer in [false, true] {
        let input = vector(array, size, integer);
        let normalized = format!(
            "list_transform([{input}], lambda v: CASE WHEN v IS NULL THEN NULL ELSE CAST('[' || array_to_string(list_transform(list_transform([sqrt(list_inner_product(v, v))], lambda norm: CASE WHEN norm = 0 THEN {zero} ELSE list_transform(v, lambda x: CAST(x / norm AS FLOAT)) END)[1], lambda x: printf('%.15e', x)), ',') || ']' AS JSON) END)[1]"
        );
        let Some(float) = float else {
            if matches_formula(expr, &format!("({normalized} IS NULL)"))? {
                validate(values, size, integer, true)?;
                return Ok((format!("({x} IS NULL)"), DuckdbType::Boolean));
            }
            for kept in 1..=size {
                if matches_formula(expr, &format!("({} IS NULL)", prefix(&input, kept)))? {
                    validate(values, size, integer, false)?;
                    return Ok((format!("({x} IS NULL)"), DuckdbType::Boolean));
                }
            }
            continue;
        };
        let i = find(expr, |v| {
            matches!(v["function"]["name"].as_str(), Some("json_extract"))
        })
        .and_then(|v| v["function"]["args"][1]["literal"]["value"].as_str())
        .and_then(|path| path.strip_prefix("$[")?.strip_suffix(']'))
        .ok_or_else(invalid)?
        .parse::<usize>()
        .map_err(|_| invalid())?;
        if i >= size {
            return Err(invalid());
        }
        let expected = format!(
            "(round(CAST(sqlbabel.{float}('{tag}', json_extract({normalized}, '$[{i}]')) AS DOUBLE) * CAST(1e3 AS DOUBLE)) / CAST(1e3 AS DOUBLE) + 0.0)"
        );
        if matches_formula(expr, &expected)? {
            validate(values, size, integer, true)?;
            let items = format!("FROM_JSON({x}, 'ARRAY<DOUBLE>')");
            let norm = format!("SQRT(AGGREGATE({items}, CAST(0 AS DOUBLE), (s, v) -> s + v * v))");
            return Ok((
                format!(
                    "(ROUND(CAST(CAST({items}[{i}] / {norm} AS FLOAT) AS DOUBLE) * 1000) / CAST(1000 AS DOUBLE) + 0.0)"
                ),
                DuckdbType::Double,
            ));
        }
    }
    Err(invalid())
}

/// The reader's VECTOR_TRUNCATE to the first `kept` components, as JSON text of `%.15e` numbers.
fn prefix(vector: &str, kept: usize) -> String {
    format!(
        "list_transform([{vector}], lambda v: CASE WHEN v IS NULL THEN NULL ELSE CAST('[' || array_to_string(list_transform(v[:{kept}], lambda x: printf('%.15e', x)), ',') || ']' AS JSON) END)[1]"
    )
}

/// VECTOR_TRUNCATE output under the reader's JSON text wrapper, which keeps its `%.15e` text unchanged.
fn truncated(
    expr: &Value,
    array: &str,
    (x, values): (&str, &[String]),
) -> Result<(String, DuckdbType), Refusal> {
    let size = declared_size(expr)?;
    for integer in [false, true] {
        let input = vector(array, size, integer);
        for kept in 1..=size {
            if matches_formula(expr, &prefix(&input, kept))? {
                validate(values, size, integer, false)?;
                return Ok((
                    format!(
                        "CASE WHEN {x} IS NULL THEN NULL ELSE CONCAT('[', ARRAY_JOIN(TRANSFORM(SLICE(FROM_JSON({x}, 'ARRAY<DOUBLE>'), 1, {kept}), v -> FORMAT_STRING('%.15e', v)), ','), ']') END"
                    ),
                    DuckdbType::Json,
                ));
            }
        }
    }
    Err(invalid())
}

/// The component count the reader's VECTOR check compares `json_array_length` with.
fn declared_size(expr: &Value) -> Result<usize, Refusal> {
    let size = find(expr, |v| {
        matches!(
            v["left"]["function"]["name"].as_str(),
            Some("json_array_length")
        )
    })
    .and_then(|v| v["right"]["literal"]["value"].as_str())
    .ok_or_else(invalid)?
    .parse::<usize>()
    .map_err(|_| invalid())?;
    if !(1..=MAX_COMPONENTS).contains(&size) {
        return Err(invalid());
    }
    Ok(size)
}

fn find(node: &Value, matches: fn(&Value) -> bool) -> Option<&Value> {
    if matches(node) {
        return Some(node);
    }
    match node {
        Value::Object(fields) => fields.values().find_map(|v| find(v, matches)),
        Value::Array(items) => items.iter().find_map(|v| find(v, matches)),
        _ => None,
    }
}

pub(super) fn vector_query(
    select: &Payload,
    (input, from): (&Input, &str),
    helper: &str,
    log: &ProvenanceLog,
) -> Result<(String, Columns), Refusal> {
    let (relation, _) = input.relation.as_ref().ok_or_else(invalid)?;
    let (key, values) = input.text_values.last().ok_or_else(invalid)?;
    if !input.columns.contains(&(key.clone(), DuckdbType::Varchar)) {
        return Err(invalid());
    }
    let items = list(select, "expressions");
    let mut columns = Columns::new();
    let mut terms: Vec<String> = Vec::new();
    let mut suffix = from.to_owned();
    if input.filtered {
        let predicate = understood(field(select, "where_clause"), "where", &["this"])?;
        let (filter, ty) = expression(field(predicate, "this"), input, log)?;
        if ty != DuckdbType::Boolean {
            return Err(invalid());
        }
        suffix.push_str(&format!(" WHERE {filter}"));
    }
    let projections = if input.grouped {
        let group = understood(field(select, "group_by"), "group_by", &["expressions"])?;
        let ([group], [first, rest @ ..]) = (list(group, "expressions"), items) else {
            return Err(invalid());
        };
        let alias = understood(&first["alias"], "alias", &["this", "alias"])?;
        let output = name(field(alias, "alias"))?;
        if !same(group, field(alias, "this")) || group.get("column").is_none() {
            return Err(invalid());
        }
        let (sql, ty) = expression(group, input, log)?;
        terms.push(format!("{sql} AS `{output}`"));
        columns.push((output, ty));
        suffix.push_str(&format!(" GROUP BY {sql}"));
        rest
    } else {
        items
    };
    let x = format!("`{relation}`.`{key}`");
    let [first, ..] = projections else {
        return Err(invalid());
    };
    let aggregate = first["alias"]["this"].get("cast").is_some();
    if input.grouped && !aggregate {
        return Err(invalid());
    }
    for item in projections {
        let alias = understood(&item["alias"], "alias", &["this", "alias"])?;
        let output = name(field(alias, "alias"))?;
        if columns.iter().any(|(k, _)| k.eq_ignore_ascii_case(&output)) {
            return Err(invalid());
        }
        let expr = field(alias, "this");
        let tag = find(expr, |v| {
            v["function"]["qualified_name"][1]["name"].as_str() == Some(JSON_CHECKED_V7)
        })
        .and_then(site)
        .ok_or_else(invalid)?;
        let source = checked(tag, &format!(r#""{relation}"."{key}""#));
        let array = json_kind_cast(&source, "ARRAY", log);
        let (sql, ty) = if aggregate {
            reduction(expr, &array, &x, values)?
        } else {
            normalize(expr, &array, (&x, values), helper)?
        };
        terms.push(format!("{sql} AS `{output}`"));
        columns.push((output, ty));
    }
    let order = order_and_limit(select, input, &columns, log)?;
    Ok((
        format!("SELECT {}{suffix}{order}", terms.join(", ")),
        columns,
    ))
}
