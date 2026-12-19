//! `CASE` and `IN (...)` written as BigQuery's, each comparison as DuckDB compares, where NaN equals NaN.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::casts::{diagnostic_arm, null_type};
use crate::duckdb::conversion::_helpers::expressions::dispatch::expression;
use crate::duckdb::conversion::_helpers::expressions::functions::shared_type;
use crate::duckdb::conversion::_helpers::expressions::operators::{boolean, compare, computed};
use crate::duckdb::conversion::_helpers::expressions::subqueries::in_subquery;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, list, node_kind, outside, refused, understood,
};
use crate::duckdb::conversion::constants::{
    CASE_KIND, CONDITIONAL_RULE, DOUBLE_ZERO, IN_KIND, MERGING_BRANCHES, ZERO_SIGN_BRANCHES_REFUSAL,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// A top-level CASE with a quoted NULL cast in a result arm, never in a predicate.
pub(crate) fn diagnostic_case(mut node: &Value) -> Result<Option<&Value>, Refusal> {
    while let Some(("paren", inner)) = node_kind(node) {
        node = field(understood(inner, "paren", &["this"])?, "this");
    }
    let Some((CASE_KIND, payload)) = node_kind(node) else {
        return Ok(None);
    };
    let case = understood(payload, CASE_KIND, &["operand", "whens", "else_"])?;
    let arms = list(case, "whens").iter().map(|pair| &pair[1]);
    Ok(arms
        .chain([&payload["else_"]])
        .any(|arm| null_type(&arm["cast"]["this"]["cast"]["to"]))
        .then_some(payload))
}

/// `CASE [operand] WHEN ... THEN ... [ELSE ...] END`: an operand's branches stay `CASE x WHEN v` where each comparison is plain `x = v`, and become `WHEN x = v` otherwise.
pub(crate) fn case(payload: &Value, site: Site<'_>, direct: bool) -> Result<Emitted, Refusal> {
    let node = understood(payload, CASE_KIND, &["operand", "whens", "else_"])?;
    let arm = if direct { diagnostic_arm } else { expression };
    let _rule = site.log.rule(CONDITIONAL_RULE);
    let operand = match field(node, "operand") {
        Value::Null => None,
        operand => Some(expression(operand, site)?),
    };
    let mut branches: Vec<(Emitted, Emitted)> = Vec::new();
    for when in list(node, "whens") {
        let Some([condition, result]) = when.as_array().map(Vec::as_slice) else {
            return Err(refused(
                CASE_KIND,
                "a WHEN branch is no condition and result".to_owned(),
            ));
        };
        branches.push((expression(condition, site)?, arm(result, site)?));
    }
    let otherwise = match field(node, "else_") {
        Value::Null => None,
        otherwise => Some(arm(otherwise, site)?),
    };
    let results: Vec<Emitted> = branches
        .iter()
        .map(|(_, result)| result.clone())
        .chain(otherwise.clone())
        .collect();
    let data_type = shared_type("case", &results)?;
    if zero_signs_both(&results) {
        return Err(outside(CASE_KIND, ZERO_SIGN_BRANCHES_REFUSAL.to_owned()));
    }
    let mut tests: Vec<String> = Vec::new();
    let mut plain = operand.is_some();
    for (condition, _) in &branches {
        match &operand {
            Some(operand) => {
                let test = compare("eq", operand, condition, site)?;
                plain &= test.sql == format!("{} = {}", operand.operand(), condition.operand());
                tests.push(test.sql);
            }
            None => {
                boolean(CASE_KIND, condition)?;
                tests.push(condition.sql.clone());
            }
        }
    }
    let head = match (&operand, plain) {
        (Some(operand), true) => format!("CASE {}", operand.sql),
        _ => "CASE".to_owned(),
    };
    let whens: Vec<String> = branches
        .iter()
        .zip(&tests)
        .map(|((condition, result), test)| match plain {
            true => format!(" WHEN {} THEN {}", condition.sql, result.sql),
            false => format!(" WHEN {test} THEN {}", result.sql),
        })
        .collect();
    let tail = match &otherwise {
        Some(otherwise) => format!(" ELSE {} END", otherwise.sql),
        None => " END".to_owned(),
    };
    Ok(computed(
        format!("{head}{}{tail}", whens.concat()),
        data_type,
        true,
    ))
}

/// Whether a CASE's or IF's DOUBLE or STRUCT `results` may hold zeros BigQuery merges: it may fold any branch to a constant and returns the first branch's zero for every equal zero, so two branches that may be zero refuse unless both are constant zeros of one sign. A NULL or a known non-zero DOUBLE is no zero.
pub(crate) fn zero_signs_both(results: &[Emitted]) -> bool {
    let holds = results
        .iter()
        .any(|result| matches!(result.data_type, DuckdbType::Double | DuckdbType::Struct));
    let zeros: Vec<Option<bool>> = results
        .iter()
        .filter_map(|result| match &result.constant {
            Some(Constant::Null) => None,
            Some(Constant::Double(number)) => {
                (*number == DOUBLE_ZERO).then_some(Some(number.is_sign_negative()))
            }
            _ => Some(None),
        })
        .collect();
    let one_sign = zeros
        .first()
        .is_some_and(|sign| sign.is_some() && zeros.iter().all(|other| other == sign));
    holds && zeros.len() >= MERGING_BRANCHES && !one_sign
}

/// `x [NOT] IN (a, b, ...)` or `x [NOT] IN (SELECT ...)`: BigQuery's `IN` where each comparison is plain `x = a`, else the `OR` of DuckDB's comparisons, which is NULL as `IN` is where none holds and one is NULL.
pub(crate) fn in_list(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, IN_KIND, &["this", "expressions", "not", "query"])?;
    let x = expression(field(node, "this"), site)?;
    if let Some(body) = node.get("query").filter(|body| !body.is_null()) {
        return in_subquery(&x, body, flag(node, "not"), site);
    }
    let values: Vec<Emitted> = list(node, "expressions")
        .iter()
        .map(|value| expression(value, site))
        .collect::<Result<_, _>>()?;
    if values.is_empty() {
        return Err(refused(IN_KIND, "IN lists no value".to_owned()));
    }
    let tests: Vec<Emitted> = values
        .iter()
        .map(|value| compare("eq", &x, value, site))
        .collect::<Result<_, _>>()?;
    let plain = tests
        .iter()
        .zip(&values)
        .all(|(test, value)| test.sql == format!("{} = {}", x.operand(), value.operand()));
    let negated = flag(node, "not");
    let sql = match (plain, negated) {
        (true, _) => {
            let listed: Vec<&str> = values.iter().map(|value| value.sql.as_str()).collect();
            let not = match negated {
                true => "NOT ",
                false => "",
            };
            format!("{} {not}IN ({})", x.operand(), listed.join(", "))
        }
        (false, true) => format!("NOT ({})", ored(&tests)),
        (false, false) => ored(&tests),
    };
    Ok(computed(sql, DuckdbType::Boolean, false))
}

/// `a OR b OR ...`: each test is a comparison or an OR of ANDs, which bind tighter than OR, so none needs parentheses.
fn ored(tests: &[Emitted]) -> String {
    let tests: Vec<&str> = tests.iter().map(|test| test.sql.as_str()).collect();
    tests.join(" OR ")
}
