//! Decimal division with explicit zero, null and partition policies.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::moments::{
    matches_formula, partition, qualified,
};
use crate::duckdb::conversion::_helpers::databricks::variance::{bounded_integer, quotient_site};
use crate::duckdb::conversion::_helpers::support::tree::outside;
use crate::duckdb::conversion::constants::{ARITHMETIC_RULE, WINDOW_RULE};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

pub(super) fn integer_quotient(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let invalid = || {
        outside(
            "div",
            "expected an exact integer quotient with matching guards".to_owned(),
        )
    };
    if input.grouped {
        return Err(invalid());
    }
    let case = &node["paren"]["this"]["case"];
    let inner = case.get("else_").unwrap_or(node);
    let args = &inner["cast"]["this"]["mul"]["left"]["cast"]["this"]["function"]["args"];
    let site = quotient_site(&args[0])?;
    let numerator = &args[1]["cast"]["this"]["column"];
    let a = bounded_integer(numerator, input)?;
    let x = qualified(numerator)?;
    let divisor = &args[2]["cast"]["this"];
    let window = divisor["function"]["args"][0]["cast"]["this"].get("window_function");
    let _rule = log.rule(if window.is_some() {
        WINDOW_RULE
    } else {
        ARITHMETIC_RULE
    });
    let (y, b) = if window.is_some() {
        let (source, target) = partition(window, input)?;
        (
            format!("nullif(CAST(sum({x}){source} AS DECIMAL(38,0)), 0)"),
            format!("NULLIF(SUM(CAST(`{a}` AS DECIMAL(38,0))){target}, 0)"),
        )
    } else {
        let column = &divisor["column"];
        (
            qualified(column)?,
            format!("`{}`", bounded_integer(column, input)?),
        )
    };
    let source = format!(
        "CAST(CAST(sqlbabel.decimal_quotient_v2('#{site}', CAST({x} AS HUGEINT), CAST({y} AS HUGEINT), 6, true) AS DECIMAL(38,0)) * 0.000001 AS DECIMAL(38,6))"
    );
    let division =
        format!("CAST(CAST(`{a}` AS DECIMAL(38,0)) / CAST({b} AS DECIMAL(38,0)) AS DECIMAL(38,6))");
    let (expected, sql) = if window.is_some() {
        (source, division)
    } else if case.is_null() {
        (
            source,
            format!(
                "CASE WHEN `{a}` IS NULL THEN NULL WHEN {b} = 0 THEN RAISE_ERROR('sqlbabel:100051#{site}: Division by zero') ELSE {division} END"
            ),
        )
    } else {
        let null_zero = case["whens"][1][0].get("or").is_some();
        let guard = |value: &str| {
            if null_zero {
                format!("{value} = 0 OR {value} IS NULL")
            } else {
                format!("{value} = 0")
            }
        };
        (
            format!(
                "(CASE WHEN {x} IS NULL THEN NULL WHEN {} THEN CAST(0 AS DECIMAL(38,6)) ELSE {source} END)",
                guard(&y)
            ),
            format!(
                "CASE WHEN `{a}` IS NULL THEN NULL WHEN {} THEN CAST(0 AS DECIMAL(38,6)) ELSE {division} END",
                guard(&b)
            ),
        )
    };
    if !matches_formula(node, &expected)? {
        return Err(invalid());
    }
    Ok((
        sql,
        DuckdbType::Decimal {
            precision: 38,
            scale: 6,
        },
    ))
}
