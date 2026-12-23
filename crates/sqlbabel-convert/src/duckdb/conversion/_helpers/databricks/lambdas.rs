//! Bind DuckDB list elements and one-based positions in a local lambda scope.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, case, cast_type, expression, guard_failure, name, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::inline_text::texts;
use crate::duckdb::conversion::_helpers::databricks::lists::element_type;
use crate::duckdb::conversion::_helpers::databricks::math::double_input;
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::records::{constructed, row_projection};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, list, node_kind, outside, understood,
};
use crate::duckdb::conversion::constants::LAMBDA_RULE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

type Scalar = (String, DuckdbType);

fn invalid() -> Refusal {
    outside(
        "lambda",
        "expected a numeric list and a binary expression over its parameters".to_owned(),
    )
}

fn variable(value: &Value) -> Result<String, Refusal> {
    let column = understood(&value["column"], "column", &["name"])?;
    name(field(column, "name"))
}

pub(super) fn comprehension(
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    let fields = understood(
        payload,
        "comprehension",
        &["this", "expression", "position", "iterator", "condition"],
    )?;
    let mut params = vec![variable(field(fields, "expression"))?];
    if !field(fields, "position").is_null() {
        params.push(variable(field(fields, "position"))?);
    }
    let items = expression(field(fields, "iterator"), input, log)?;
    let body = field(fields, "this");
    let condition = field(fields, "condition");
    if condition.is_null() {
        mapped(items, &params, (body, false), log)
    } else if variable(body)?.eq_ignore_ascii_case(&params[0]) {
        mapped(items, &params, (condition, true), log)
    } else {
        Err(invalid())
    }
}

/// Keep the finite inputs for a logarithm after an inner transform nulls zero magnitudes.
fn nonzero_magnitude(item: &Value, input: &Input) -> Result<(String, Vec<Option<f64>>), Refusal> {
    let (_, [array, lambda]) = scalar(&item["cast"]["this"]["subscript"]["this"]["function"])?
    else {
        return Err(invalid());
    };
    let [binding] = lambda["lambda"]["parameters"]
        .as_array()
        .ok_or_else(invalid)?
        .as_slice()
    else {
        return Err(invalid());
    };
    let var = name(binding)?;
    let (_, [arg]) = scalar(&array["array"]["expressions"][0]["cast"]["this"]["function"])? else {
        return Err(invalid());
    };
    let (key, DuckdbType::Double) = bound_column(&arg["column"], input)? else {
        return Err(invalid());
    };
    let source = qualified(&arg["column"])?;
    let expected = format!(
        "CAST(list_transform([CAST(abs({source}) AS DOUBLE)], lambda {var}: nullif({var}, 0))[1] AS DOUBLE)"
    );
    if !var.starts_with(|c: char| c.is_ascii_alphabetic())
        || var.contains(' ')
        || !matches_formula(item, &expected)?
    {
        return Err(invalid());
    }
    let (_, values) = input
        .numeric_values
        .iter()
        .find(|(k, _)| *k == key)
        .ok_or_else(invalid)?;
    let magnitudes: Vec<Option<f64>> = values
        .iter()
        .map(|x| match x {
            None | Some(0.0) => None,
            Some(v) => Some(v.abs()),
        })
        .collect();
    Ok((format!("NULLIF(ABS(`{key}`), 0D)"), magnitudes))
}

pub(super) fn lambda_call(
    op: &str,
    args: &[Value],
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    let [items, lambda, rest @ ..] = args else {
        return Err(invalid());
    };
    let fields = understood(
        &lambda["lambda"],
        "lambda",
        &["parameters", "parameter_types", "body", "colon"],
    )?;
    if list(fields, "parameter_types")
        .iter()
        .any(|ty| !ty.is_null())
    {
        return Err(invalid());
    }
    let params = list(fields, "parameters")
        .iter()
        .map(name)
        .collect::<Result<Vec<_>, _>>()?;
    let body = field(fields, "body");
    if matches!(op, "list_transform")
        && rest.is_empty()
        && let [parameter] = params.as_slice()
        && parameter.starts_with(|c: char| c.is_ascii_alphabetic())
        && !parameter.contains(' ')
        && let Some(payload) = body.get("case")
        && let Some(array) = items.get("array")
        && let [item] = list(understood(array, "array", &["expressions"])?, "expressions")
        && (matches!(item["cast"]["to"]["data_type"].as_str(), Some("big_int"))
            || double_input(item, input).is_some()
            || item["cast"]["this"].get("subscript").is_some()
                && matches!(scalar(&payload["else_"]["function"]), Ok((op, [_])) if op == "ln")
            || (item.get("column").is_some() && payload["else_"]["cast"].is_object())
            || item["function"]["name"].as_str().is_some_and(|name| {
                name.eq_ignore_ascii_case("row")
                    || name.eq_ignore_ascii_case("unicode")
                    || name.eq_ignore_ascii_case("unhex")
                    || name.eq_ignore_ascii_case("replace")
                        && payload["else_"].get("column").is_some()
            }))
    {
        let _rule = log.rule(LAMBDA_RULE);
        let mut local = Input::default();
        let value = if let Some(row) = row_projection(item, input, log)? {
            local.records.push((parameter.clone(), row.fields));
            row.sql
        } else if item["cast"]["this"].get("subscript").is_some()
            && matches!(target_type(&item["cast"]["to"]), Ok(DuckdbType::Double))
        {
            let (sql, magnitudes) = nonzero_magnitude(item, input)?;
            local.cast_values.push((parameter.clone(), magnitudes));
            local.columns.push((parameter.clone(), DuckdbType::Double));
            sql
        } else {
            let (value, ty) = expression(item, input, log)?;
            if let Some((_, values)) = double_input(item, input) {
                local.cast_values.push((parameter.clone(), values.clone()));
            }
            if item.get("column").is_some() {
                let values = texts(item, input).ok_or_else(invalid)?;
                local.text_values.push((
                    parameter.clone(),
                    values.into_iter().map(str::to_owned).collect(),
                ));
            } else if let Ok((op, [source, pattern, replacement])) = scalar(&item["function"])
                && matches!(op.as_str(), "replace")
            {
                let values = texts(source, input).ok_or_else(invalid)?;
                let pattern = literal(pattern)?;
                let replacement = literal(replacement)?;
                if pattern.is_empty() || replacement.len() > pattern.len() {
                    return Err(invalid());
                }
                local.text_values.push((
                    parameter.clone(),
                    values
                        .into_iter()
                        .map(|s| s.replace(pattern, replacement))
                        .collect(),
                ));
            }
            local.columns.push((parameter.clone(), ty));
            value
        };
        let (mapped, ty) = case(payload, &local, log, true)?;
        if !matches!(
            ty,
            DuckdbType::Varchar
                | DuckdbType::Boolean
                | DuckdbType::Double
                | DuckdbType::INTEGER
                | DuckdbType::Blob
        ) {
            return Err(invalid());
        }
        return Ok((
            format!("TRANSFORM(ARRAY({value}), {parameter} -> {mapped})"),
            DuckdbType::list_of(ty),
        ));
    }
    let narrow = || -> Result<Scalar, Refusal> {
        let items = expression(items, input, log)?;
        match (op, rest) {
            ("list_transform" | "list_apply" | "array_transform" | "array_apply" | "apply", []) => {
                mapped(items, &params, (body, false), log)
            }
            ("list_filter" | "array_filter" | "filter", []) => {
                mapped(items, &params, (body, true), log)
            }
            ("list_reduce" | "array_reduce" | "reduce", [] | [_]) => {
                if rest.is_empty()
                    && args[0].get("array").is_some()
                    && items.1 == DuckdbType::list_of(DuckdbType::Boolean)
                    && let [a, b] = params.as_slice()
                    && !a.eq_ignore_ascii_case(b)
                    && let Some((kind @ ("and" | "or"), op)) = node_kind(body)
                {
                    let _rule = log.rule(LAMBDA_RULE);
                    let fields = understood(op, kind, &["left", "right"])?;
                    if !variable(field(fields, "left"))?.eq_ignore_ascii_case(a)
                        || !variable(field(fields, "right"))?.eq_ignore_ascii_case(b)
                    {
                        return Err(invalid());
                    }
                    let seed = matches!(kind, "and");
                    return Ok((
                        format!(
                            "AGGREGATE({}, {seed}, (a, b) -> a {} b)",
                            items.0,
                            kind.to_ascii_uppercase()
                        ),
                        DuckdbType::Boolean,
                    ));
                }
                if rest.is_empty() && args[0].get("column").is_none() {
                    return Err(invalid());
                }
                let seed = rest
                    .first()
                    .map(|x| expression(x, input, log))
                    .transpose()?;
                reduce(items, &params, (body, seed), log)
            }
            _ => Err(invalid()),
        }
    };
    narrow().or_else(|refusal| match (op, rest, params.as_slice()) {
        ("list_transform", [], [parameter]) => {
            singleton((items, parameter), body, input, log)?.ok_or(refusal)
        }
        _ => Err(refusal),
    })
}

/// Bind one scalar or record in a lambda; a record's own refusal explains the transform's.
fn singleton(
    (items, parameter): (&Value, &str),
    body: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    if !parameter.starts_with(|c: char| c.is_ascii_alphabetic())
        || !parameter
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Ok(None);
    }
    let Some(Ok(array)) = items
        .get("array")
        .map(|a| understood(a, "array", &["expressions"]))
    else {
        return Ok(None);
    };
    let [item] = list(array, "expressions") else {
        return Ok(None);
    };
    let (value, local) = if let Some(record) = constructed(item, input, log)? {
        let local = Input {
            records: vec![(parameter.to_owned(), record.fields)],
            ..Input::default()
        };
        (record.sql, lambda_body(body, &local, log)?)
    } else {
        let Ok((value, bound)) = expression(item, input, log) else {
            return Ok(None);
        };
        // A coordinate or cell pair binds as an array the body reads by position.
        if !plain(&bound)
            && bound != DuckdbType::list_of(DuckdbType::Double)
            && bound != DuckdbType::list_of(DuckdbType::BIGINT)
        {
            return Ok(None);
        }
        let local = Input {
            columns: vec![(parameter.to_owned(), bound)],
            ..Input::default()
        };
        let Ok(mapped) = lambda_body(body, &local, log) else {
            return Ok(None);
        };
        (value, mapped)
    };
    let (mapped, result) = local;
    if !plain(&result) {
        return Ok(None);
    }
    let _rule = log.rule(LAMBDA_RULE);
    Ok(Some((
        format!("TRANSFORM(ARRAY({value}), {parameter} -> {mapped})"),
        DuckdbType::list_of(result),
    )))
}

/// `list_transform([x], lambda p: body)[1]` applies the body to `x` once, so its result may be
/// a coordinate pair, which no list may hold here.
pub(super) fn applied(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    let pair = |ty: &DuckdbType| {
        plain(ty)
            || *ty == DuckdbType::list_of(DuckdbType::Double)
            || *ty == DuckdbType::list_of(DuckdbType::BIGINT)
    };
    let Ok((op, [items, lambda])) = scalar(&node["subscript"]["this"]["function"]) else {
        return Ok(None);
    };
    let index = &node["subscript"]["index"]["literal"];
    if op != "list_transform"
        || index["literal_type"].as_str() != Some("number")
        || index["value"].as_str() != Some("1")
    {
        return Ok(None);
    }
    let [item] = items["array"]["expressions"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    else {
        return Ok(None);
    };
    let [parameter] = lambda["lambda"]["parameters"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    else {
        return Ok(None);
    };
    let parameter = name(parameter)?;
    if !parameter.starts_with(|c: char| c.is_ascii_alphabetic())
        || !parameter
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || lambda["lambda"]["parameter_types"]
            .as_array()
            .is_some_and(|t| t.iter().any(|ty| !ty.is_null()))
    {
        return Ok(None);
    }
    let Ok((value, bound)) = expression(item, input, log) else {
        return Ok(None);
    };
    if !pair(&bound) {
        return Ok(None);
    }
    let local = Input {
        columns: vec![(parameter.clone(), bound)],
        ..Input::default()
    };
    let Ok((mapped, result)) = lambda_body(&lambda["lambda"]["body"], &local, log) else {
        return Ok(None);
    };
    if !pair(&result) {
        return Ok(None);
    }
    let _rule = log.rule(LAMBDA_RULE);
    Ok(Some((
        format!("TRANSFORM(ARRAY({value}), {parameter} -> {mapped})[0]"),
        result,
    )))
}

/// A conditional body may raise on its selected branch, as Databricks evaluates only that branch.
fn lambda_body(body: &Value, local: &Input, log: &ProvenanceLog) -> Result<Scalar, Refusal> {
    match body.get("case") {
        Some(payload) => case(payload, local, log, true),
        None => expression(body, local, log),
    }
}

/// Scalar values a Databricks lambda binds and returns with the same meaning.
fn plain(ty: &DuckdbType) -> bool {
    matches!(
        *ty,
        DuckdbType::INTEGER
            | DuckdbType::BIGINT
            | DuckdbType::Double
            | DuckdbType::Varchar
            | DuckdbType::Boolean
            | DuckdbType::Decimal { .. }
    )
}

fn operands<'a>(body: &'a Value, params: &[String]) -> Result<(&'static str, &'a Value), Refusal> {
    let (kind, payload) = node_kind(body).ok_or_else(invalid)?;
    let symbol = match kind {
        "add" => "+",
        "sub" => "-",
        "mul" => "*",
        "gt" => ">",
        "lt" => "<",
        "gte" => ">=",
        "lte" => "<=",
        _ => return Err(invalid()),
    };
    let pair = understood(payload, kind, &["left", "right"])?;
    let first = params.first().ok_or_else(invalid)?;
    if !variable(field(pair, "left"))?.eq_ignore_ascii_case(first)
        || params.get(1).is_some_and(|p| p.eq_ignore_ascii_case(first))
    {
        return Err(invalid());
    }
    Ok((symbol, field(pair, "right")))
}

fn applies_to(mut node: &Value, operations: &[&str], parameter: &str) -> bool {
    for expected in operations {
        let Ok((op, [arg])) = scalar(&node["function"]) else {
            return false;
        };
        if op != *expected {
            return false;
        }
        node = arg;
    }
    variable(node).is_ok_and(|name| name.eq_ignore_ascii_case(parameter))
}

/// Keep the full-match guard: the target decoders alone accept odd hex lengths or missing padding.
fn encoded_text(body: &Value, parameter: &str, log: &ProvenanceLog) -> Result<String, Refusal> {
    let case = understood(&body["case"], "case", &["whens"])?;
    let [pair] = list(case, "whens") else {
        return Err(invalid());
    };
    if let Some(test) = pair[0].get("is_null") {
        understood(test, "is_null", &["this", "not"])?;
        let (op, [inner, fallback]) = scalar(&pair[1]["function"])? else {
            return Err(invalid());
        };
        let cast = understood(&fallback["cast"], "cast", &["this", "to"])?;
        if test["not"].as_bool() != Some(true)
            || !variable(&test["this"])?.eq_ignore_ascii_case(parameter)
            || !matches!(op.as_str(), "coalesce")
            || target_type(field(cast, "to"))? != DuckdbType::Varchar
        {
            return Err(invalid());
        }
        let message = guard_failure(field(cast, "this"))?.ok_or_else(invalid)?;
        let error = string_literal(literal(message)?);
        let (binding, decoded) = if let Some(nested) = inner.get("case") {
            let [checked] = list(understood(nested, "case", &["whens"])?, "whens") else {
                return Err(invalid());
            };
            ("x".to_owned(), encoded_value(checked, parameter)?)
        } else {
            if !parameter.starts_with(|c: char| c.is_ascii_alphabetic())
                || parameter.contains(' ')
                || !matches!(scalar(&inner["subscript"]["this"]["function"]), Ok((op, _)) if op == "list_transform")
            {
                return Err(invalid());
            }
            let local = Input {
                columns: vec![(parameter.to_owned(), DuckdbType::Varchar)],
                ..Input::default()
            };
            let (sql, ty) = expression(inner, &local, log)?;
            if ty != DuckdbType::Varchar {
                return Err(invalid());
            }
            (parameter.to_owned(), sql)
        };
        return Ok(format!(
            "{binding} -> CASE WHEN {binding} IS NOT NULL THEN COALESCE({decoded}, CAST(RAISE_ERROR({error}) AS STRING)) END"
        ));
    }
    Ok(format!("x -> {}", encoded_value(pair, parameter)?))
}

fn encoded_value(pair: &Value, parameter: &str) -> Result<String, Refusal> {
    let (op, args) = scalar(&pair[0]["function"])?;
    let [value, pattern] = args else {
        return Err(invalid());
    };
    if !matches!(op.as_str(), "regexp_full_match")
        || !variable(value)?.eq_ignore_ascii_case(parameter)
    {
        return Err(invalid());
    }
    let applies = |ops: &[&str]| applies_to(&pair[1], ops, parameter);
    let result = match literal(pattern)? {
        "(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?"
            if applies(&["hex", "from_base64"]) =>
        {
            return Ok(r"CASE WHEN LENGTH(x) % 4 = 0 AND x RLIKE r'\A[A-Za-z0-9+/]*={0,2}\z' THEN HEX(UNBASE64(x)) END".to_owned());
        }
        "(?:[0-9A-Fa-f]{2})*" if applies(&["upper"]) => "UPPER(x)",
        "(?:[0-9A-Fa-f]{2})*" if applies(&["try", "decode", "unhex"]) => {
            "TRY_VALIDATE_UTF8(CAST(UNHEX(x) AS STRING))"
        }
        _ => return Err(invalid()),
    };
    Ok(format!(
        "CASE WHEN LENGTH(x) % 2 = 0 AND NOT (x RLIKE '[^0-9A-Fa-f]') THEN {result} END"
    ))
}

fn mapped(
    (sql, ty): Scalar,
    params: &[String],
    (body, filter): (&Value, bool),
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    let _rule = log.rule(LAMBDA_RULE);
    let element = element_type(ty)?;
    if !filter
        && let [parameter] = params
        && ty == DuckdbType::list_of(DuckdbType::Varchar)
    {
        if body.get("case").is_some() {
            let mapped = encoded_text(body, parameter, log)?;
            return Ok((format!("TRANSFORM({sql}, {mapped})"), ty));
        }
        if applies_to(body, &["try", "decode", "unhex"], parameter) {
            return Ok((
                format!(
                    "TRANSFORM({sql}, x -> TRY_VALIDATE_UTF8(CAST(UNHEX(CONCAT(REPEAT('0', LENGTH(x) % 2), x)) AS STRING)))"
                ),
                ty,
            ));
        }
        if parameter.starts_with(|c: char| c.is_ascii_alphabetic())
            && !parameter.contains(' ')
            && matches!(scalar(&body["subscript"]["this"]["function"]), Ok((op, _)) if op == "list_transform")
        {
            let local = Input {
                columns: vec![(parameter.clone(), element)],
                ..Input::default()
            };
            let (mapped, result) = expression(body, &local, log)?;
            if result == element {
                return Ok((format!("TRANSFORM({sql}, {parameter} -> {mapped})"), ty));
            }
        }
    }
    if filter
        && let [parameter] = params
        && parameter.starts_with(|c: char| c.is_ascii_alphabetic())
        && ty == DuckdbType::list_of(DuckdbType::INTEGER)
        && body.get("eq").is_some()
    {
        let local = Input {
            columns: vec![(parameter.clone(), element)],
            ..Input::default()
        };
        let (predicate, _) = expression(body, &local, log)?;
        return Ok((format!("FILTER({sql}, {parameter} -> {predicate})"), ty));
    }
    let (symbol, rhs) = operands(body, params)?;
    if !matches!(ty, DuckdbType::List(_))
        || !matches!(element, DuckdbType::INTEGER | DuckdbType::Double)
        || filter != matches!(symbol, ">" | "<" | ">=" | "<=")
    {
        return Err(invalid());
    }
    let (binding, right, result) = match params {
        [parameter]
            if matches!(symbol, "*")
                && element == DuckdbType::Double
                && variable(rhs).is_ok_and(|name| name.eq_ignore_ascii_case(parameter)) =>
        {
            ("x", "x".to_owned(), element)
        }
        [_] if rhs.get("literal").is_some() => {
            let (value, t) = expression(rhs, &Input::default(), log)?;
            if t != DuckdbType::INTEGER {
                return Err(invalid());
            }
            ("x", value, element)
        }
        [_, index] if variable(rhs)?.eq_ignore_ascii_case(index) => {
            let result = if element == DuckdbType::INTEGER {
                DuckdbType::BIGINT
            } else {
                element
            };
            ("(x, i)", "(i + 1L)".to_owned(), result)
        }
        _ => return Err(invalid()),
    };
    let (op, output) = if filter {
        ("FILTER", ty)
    } else {
        ("TRANSFORM", DuckdbType::list_of(result))
    };
    Ok((
        format!("{op}({sql}, {binding} -> x {symbol} {right})"),
        output,
    ))
}

fn reduce(
    (sql, ty): Scalar,
    params: &[String],
    (body, seed): (&Value, Option<Scalar>),
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    let _rule = log.rule(LAMBDA_RULE);
    let element = element_type(ty)?;
    let [_, second] = params else {
        return Err(invalid());
    };
    let (symbol, rhs) = operands(body, params)?;
    if !matches!(ty, DuckdbType::List(_))
        || !matches!(element, DuckdbType::INTEGER | DuckdbType::Double)
        || !matches!(symbol, "+" | "-" | "*")
        || !variable(rhs)?.eq_ignore_ascii_case(second)
    {
        return Err(invalid());
    }
    let (items, start) = match seed {
        Some((value, t)) if t == element || t == DuckdbType::INTEGER => {
            (sql, format!("CAST({value} AS {})", cast_type(t, element)?))
        }
        None => (
            format!("SLICE({sql}, 2, ARRAY_SIZE({sql}))"),
            format!("{sql}[0]"),
        ),
        _ => return Err(invalid()),
    };
    Ok((
        format!("AGGREGATE({items}, {start}, (a, b) -> a {symbol} b)"),
        element,
    ))
}
