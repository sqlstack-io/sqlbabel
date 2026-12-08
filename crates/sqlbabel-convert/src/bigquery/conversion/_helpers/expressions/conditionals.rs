//! `CASE`, `IF`, `COALESCE`, `IFNULL` and `NULLIF`, their branches coerced to one type.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{
    coerced, common_type, expression, rendered,
};
use crate::bigquery::conversion::_helpers::expressions::operators::{
    compared, equal_sql, may_be_nan,
};
use crate::bigquery::conversion::_helpers::support::guards::typed;
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, list, outside, refused, understood,
};
use crate::bigquery::conversion::constants::{CONDITIONAL_RULE, IFNULL_ARITY, IFNULL_NAME};
use crate::bigquery::conversion::models::{BigqueryType, Emitted};

/// `CASE [x] WHEN ... THEN ... [ELSE ...] END`; a simple CASE over values that may be NaN is written as a searched one, NaN matching nothing as in BigQuery.
pub(crate) fn case(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "case", &["operand", "whens", "else_"])?;
    let operand = match field(node, "operand") {
        Value::Null => None,
        operand => Some(expression(operand, site)?),
    };
    let mut tests: Vec<Emitted> = Vec::new();
    let mut results: Vec<Emitted> = Vec::new();
    for when in list(node, "whens") {
        let [test, result] = when.as_array().map_or(&[][..], Vec::as_slice) else {
            return Err(refused("case", "a WHEN has no test and result".to_owned()));
        };
        tests.push(expression(test, site)?);
        results.push(expression(result, site)?);
    }
    let otherwise = match field(node, "else_") {
        Value::Null => None,
        otherwise => Some(expression(otherwise, site)?),
    };
    let _rule = site.log.rule(CONDITIONAL_RULE);
    let mut branches = results.clone();
    branches.extend(otherwise.clone());
    let data_type = branch_type("case", &branches)?;
    let searched = operand
        .as_ref()
        .is_none_or(|operand| may_be_nan(operand) || tests.iter().any(may_be_nan));
    let (head, tests): (String, Vec<String>) = match &operand {
        Some(operand) if searched => (
            "CASE ".to_owned(),
            tests
                .iter()
                .map(|test| equal_sql(operand, test))
                .collect::<Result<_, _>>()?,
        ),
        Some(operand) => {
            let mut all = tests.clone();
            all.push(operand.clone());
            let Some(compared_type) = common_type(&all) else {
                return Err(outside(
                    "case",
                    "the CASE operand and its WHEN values have no common type".to_owned(),
                ));
            };
            (
                format!("CASE {} ", rendered(&coerced(operand, compared_type))),
                tests
                    .iter()
                    .map(|test| rendered(&coerced(test, compared_type)))
                    .collect(),
            )
        }
        None => (
            "CASE ".to_owned(),
            tests.iter().map(condition_sql).collect::<Result<_, _>>()?,
        ),
    };
    let mut sql = head;
    for (test, result) in tests.iter().zip(&results) {
        sql.push_str(&format!(
            "WHEN {test} THEN {} ",
            rendered(&coerced(result, data_type))
        ));
    }
    if let Some(otherwise) = &otherwise {
        sql.push_str(&format!(
            "ELSE {} ",
            rendered(&coerced(otherwise, data_type))
        ));
    }
    sql.push_str("END");
    Ok(typed(format!("({sql})"), data_type))
}

/// The SQL of a searched CASE's WHEN condition.
fn condition_sql(test: &Emitted) -> Result<String, Refusal> {
    Ok(condition(test)?.sql)
}

/// The type the branches coerce to: a bare NULL alone is INT64.
fn branch_type(kind: &str, branches: &[Emitted]) -> Result<BigqueryType, Refusal> {
    match common_type(branches) {
        Some(BigqueryType::Null) => Ok(BigqueryType::Int64),
        Some(data_type) => Ok(data_type),
        None => Err(outside(kind, "the branches have no common type".to_owned())),
    }
}

/// A value read as a condition: a BOOL or a NULL.
fn condition(value: &Emitted) -> Result<Emitted, Refusal> {
    match value.data_type {
        BigqueryType::Bool | BigqueryType::Null => Ok(value.clone()),
        data_type => Err(outside(
            "case",
            format!("a WHEN condition reads a BOOL, not {}", data_type.name()),
        )),
    }
}

/// `IF(condition, then, else)`.
pub(crate) fn if_call(arguments: &[Emitted]) -> Result<Emitted, Refusal> {
    let [test, then, otherwise] = arguments else {
        return Err(refused("if", "IF takes three arguments".to_owned()));
    };
    let test = condition(test)?;
    let data_type = branch_type("if", &[then.clone(), otherwise.clone()])?;
    Ok(typed(
        format!(
            "(CASE WHEN {} THEN {} ELSE {} END)",
            test.sql,
            rendered(&coerced(then, data_type)),
            rendered(&coerced(otherwise, data_type))
        ),
        data_type,
    ))
}

/// `COALESCE(a, ...)` and `IFNULL(a, b)`: the first argument that is not NULL.
pub(crate) fn coalesce(name: &str, arguments: &[Emitted]) -> Result<Emitted, Refusal> {
    if arguments.is_empty() || (name == IFNULL_NAME && arguments.len() != IFNULL_ARITY) {
        return Err(refused(
            "coalesce",
            format!("{name} takes {} arguments", arguments.len()),
        ));
    }
    let data_type = branch_type("coalesce", arguments)?;
    let items: Vec<String> = arguments
        .iter()
        .map(|argument| rendered(&coerced(argument, data_type)))
        .collect();
    Ok(typed(format!("coalesce({})", items.join(", ")), data_type))
}

/// `NULLIF(a, b)`: NULL where `a` equals `b`, compared as BigQuery compares them, NaN equal to nothing.
pub(crate) fn nullif(arguments: &[Emitted]) -> Result<Emitted, Refusal> {
    let [value, other] = arguments else {
        return Err(refused("nullif", "NULLIF takes two arguments".to_owned()));
    };
    let data_type = branch_type("nullif", std::slice::from_ref(value))?;
    let value = coerced(value, data_type);
    if may_be_nan(&value) || may_be_nan(other) {
        let equal = compared("eq", &value, other)?;
        return Ok(typed(
            format!("(CASE WHEN {} THEN NULL ELSE {} END)", equal.sql, value.sql),
            data_type,
        ));
    }
    let Some(compared_type) = common_type(&[value.clone(), other.clone()]) else {
        return Err(outside(
            "nullif",
            "NULLIF's arguments have no common type".to_owned(),
        ));
    };
    match compared_type == data_type {
        true => Ok(typed(
            format!(
                "nullif({}, {})",
                rendered(&value),
                rendered(&coerced(other, data_type))
            ),
            data_type,
        )),
        false => Ok(typed(
            format!(
                "(CASE WHEN {} = {} THEN NULL ELSE {} END)",
                coerced(&value, compared_type).sql,
                coerced(other, compared_type).sql,
                value.sql
            ),
            data_type,
        )),
    }
}
