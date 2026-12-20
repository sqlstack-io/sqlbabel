//! Keep guarded pair statistics in their original order of floating-point operations.

use serde_json::Value;
use sqlbabel_blocks::floats::main::pair_moments::pair_moments;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::aggregates::full_partition;
use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, guard_failure, name,
};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::support::tree::{node_kind, outside};
use crate::duckdb::conversion::constants::{AGGREGATE_RULE, WINDOW_RULE};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn invalid() -> Refusal {
    outside(
        "case",
        "expected guarded moments over complete pairs".to_owned(),
    )
}

fn qualified(column: &Value) -> Result<String, Refusal> {
    let field = name(&column["name"])?;
    if column["table"].is_null() {
        return Ok(format!("\"{field}\""));
    }
    let table = name(&column["table"])?;
    Ok(format!("\"{table}\".\"{field}\""))
}

fn coordinate(test: &Value, input: &Input) -> Result<(String, String), Refusal> {
    let value = &test["is_null"]["this"]["paren"]["this"];
    let cast = value.get("cast");
    let column = &cast.map_or(value, |c| &c["this"])["column"];
    let (key, ty) = bound_column(column, input)?;
    match ty {
        DuckdbType::Decimal { scale: 0, .. }
            if cast.is_some() && input.small_decimals.contains(&key) => {}
        DuckdbType::Double
            if input
                .numeric_values
                .iter()
                .find(|(k, _)| *k == key)
                .is_some_and(|(_, vs)| vs.iter().flatten().all(|v| (4.0 * v).is_finite())) => {}
        _ => return Err(invalid()),
    }
    let source = qualified(column)?;
    let target = format!("`{key}`");
    if cast.is_some() {
        return Ok((
            format!("CAST({source} AS DOUBLE)"),
            format!("CAST({target} AS DOUBLE)"),
        ));
    }
    Ok((source, target))
}

/// Compare every filter, partition and divisor, ignoring only source positions.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter().all(|(k, v)| {
                    y.get(k)
                        .is_some_and(|w| matches!(k.as_str(), "span") || same(v, w))
                })
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(v, w)| same(v, w))
        }
        _ => a == b,
    }
}

fn matches_formula(node: &Value, sql: &str) -> Result<bool, Refusal> {
    let parsed = sqlbabel_parse::duckdb::parse(&format!("SELECT {sql}")).map_err(|_| invalid())?;
    let [statement] = parsed.statements.as_slice() else {
        return Err(invalid());
    };
    let tree = serde_json::to_value(statement).map_err(|_| invalid())?;
    Ok(parsed.gaps.is_empty() && same(node, &tree["select"]["expressions"][0]))
}

pub(super) fn paired(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    let branches = &node["paren"]["this"]["case"]["whens"];
    let Some((op @ ("lt" | "eq"), first)) = node_kind(&branches[0][0]) else {
        return Ok(None);
    };
    let guard = &branches[if matches!(op, "eq") { 2 } else { 1 }];
    if guard[0].get("not").is_none() {
        return Ok(None);
    }
    let Some(message) = guard_failure(&guard[1])? else {
        return Ok(None);
    };
    let count = &first["left"];
    let window = count.get("window_function");
    let call = &window.map_or(count, |w| &w["this"])["function"];
    let pair = &call["args"][0]["case"]["whens"][0][0]["and"];
    if pair.is_null() {
        return Ok(None);
    }
    let _rule = log.rule(if window.is_some() {
        WINDOW_RULE
    } else {
        AGGREGATE_RULE
    });
    let (x, a) = coordinate(&pair["left"], input)?;
    let (y, b) = coordinate(&pair["right"], input)?;
    let (over, target) = match window {
        None => (String::new(), String::new()),
        Some(w) if !input.grouped => {
            let target = full_partition(w, input)?;
            let source = match w["over"]["partition_by"].as_array().map(Vec::as_slice) {
                Some([]) => " OVER ()".to_owned(),
                Some([key]) => format!(" OVER (PARTITION BY {})", qualified(&key["column"])?),
                _ => return Err(invalid()),
            };
            (source, format!(" {target}"))
        }
        _ => return Err(invalid()),
    };
    let error = raised(literal(message)?);
    let choices: &[&str] = match (op, branches.as_array().map(Vec::len)) {
        ("eq", Some(3)) => &["REGR_SXX", "REGR_SXY", "REGR_SYY"],
        ("lt", Some(3)) => &["REGR_SLOPE", "REGR_INTERCEPT"],
        ("lt", Some(4)) => &["CORR", "REGR_R2"],
        _ => return Err(invalid()),
    };
    for statistic in choices {
        let expected = pair_moments((&x, None), (&y, None), (statistic, &over), &error);
        if matches_formula(node, &expected)? {
            let (text, _) = expression(message, &Input::default(), log)?;
            let failure = format!("RAISE_ERROR({text})");
            let grid = |v: &str| Some(format!("(4 * ({v})) % 1 = 0"));
            return Ok(Some(pair_moments(
                (&a, grid(&a)),
                (&b, grid(&b)),
                (statistic, &target),
                &failure,
            )));
        }
    }
    Err(invalid())
}
