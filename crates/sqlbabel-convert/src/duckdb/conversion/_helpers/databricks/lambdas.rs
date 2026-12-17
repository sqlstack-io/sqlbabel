//! Bind DuckDB list elements and one-based positions in a local lambda scope.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    cast_type, column, expression, name,
};
use crate::duckdb::conversion::_helpers::databricks::lists::element_type;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, list, node_kind, outside, understood,
};
use crate::duckdb::conversion::constants::LAMBDA_RULE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

type Scalar = (String, DuckdbType);

pub(super) fn nonempty(node: &Value, index: usize) -> bool {
    if let Some(union) = node.get("union") {
        return nonempty(&union["left"], index) && nonempty(&union["right"], index);
    }
    let cell = &node["select"]["expressions"][index]["alias"]["this"];
    let value = cell.get("cast").map_or(cell, |cast| &cast["this"]);
    value.get("null").is_some()
        || value["array"]["expressions"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
}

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
    let items = expression(items, input, log)?;
    match (op, rest) {
        ("list_transform" | "list_apply" | "array_transform" | "array_apply" | "apply", []) => {
            mapped(items, &params, (body, false), log)
        }
        ("list_filter" | "array_filter" | "filter", []) => {
            mapped(items, &params, (body, true), log)
        }
        ("list_reduce" | "array_reduce" | "reduce", [] | [_]) => {
            if rest.is_empty() {
                let (key, _) = column(args[0].get("column").ok_or_else(invalid)?, &input.columns)?;
                if !input.nonempty_lists.contains(&key) {
                    return Err(outside(
                        "list_reduce",
                        "an unseeded reduction needs a nonempty list".to_owned(),
                    ));
                }
            }
            let seed = rest
                .first()
                .map(|x| expression(x, input, log))
                .transpose()?;
            reduce(items, &params, (body, seed), log)
        }
        _ => Err(invalid()),
    }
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

fn mapped(
    (sql, ty): Scalar,
    params: &[String],
    (body, filter): (&Value, bool),
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    let _rule = log.rule(LAMBDA_RULE);
    let element = element_type(ty)?;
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
