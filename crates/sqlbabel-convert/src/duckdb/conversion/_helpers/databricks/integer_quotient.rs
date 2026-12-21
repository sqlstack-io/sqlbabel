//! Decimal division with explicit zero, null and partition policies.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::bound_column;
use crate::duckdb::conversion::_helpers::databricks::moments::{
    matches_formula, partition, qualified,
};
use crate::duckdb::conversion::_helpers::databricks::variance::{bounded_integer, quotient_site};
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::tree::outside;
use crate::duckdb::conversion::constants::{
    ARITHMETIC_RULE, MAX_DECIMAL_PRECISION, MIN_ADJUSTED_SCALE, WINDOW_RULE,
};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn operand(node: &Value, input: &Input) -> Result<(String, String, u8), Refusal> {
    let column = node
        .pointer("/paren/this/add/left/mul/left/cast/this/function/args/0/cast/this/column")
        .unwrap_or(&node["cast"]["this"]["column"]);
    let (
        key,
        DuckdbType::Decimal {
            scale: scale @ (0 | 2 | 10),
            ..
        },
    ) = bound_column(column, input)?
    else {
        return Err(outside("div", "expected decimal operands".to_owned()));
    };
    let name = qualified(column)?;
    let source = if scale == 0 {
        format!("CAST({name} AS HUGEINT)")
    } else {
        let factor = 10_i128.pow(u32::from(scale));
        let x = format!("CAST({name} AS DECIMAL(38,{scale}))");
        format!(
            "(CAST(trunc({x}) AS HUGEINT) * {factor} + CAST(({x} - trunc({x})) * {factor} AS HUGEINT))"
        )
    };
    Ok((source, key, scale))
}

/// Leave exactly the requested scale after the target caps division at 38 digits.
fn plain_division(
    node: &Value,
    args: &Value,
    input: &Input,
    site: &str,
) -> Result<(String, DuckdbType), Refusal> {
    let invalid = || {
        outside(
            "div",
            "expected bounded decimal division with one rounding step".to_owned(),
        )
    };
    let (left, a, lhs) = operand(&args[1], input)?;
    let (right, b, rhs) = operand(&args[2], input)?;
    let ty = target_type(&node["cast"]["to"])?;
    let DuckdbType::Decimal {
        precision,
        scale: scale @ (6 | 8 | 12),
    } = ty
    else {
        return Err(invalid());
    };
    let shift = (scale + rhs).checked_sub(lhs).ok_or_else(invalid)?;
    let digits = precision
        .checked_sub(scale + rhs)
        .and_then(|d| d.checked_sub(1))
        .ok_or_else(invalid)?;
    let limit = 10_f64.powi(i32::from(digits));
    let (_, rows) = input
        .cast_values
        .iter()
        .find(|(k, _)| k == &a)
        .ok_or_else(invalid)?;
    let declared = input.columns.iter().any(|(k, t)| {
        k == &a && matches!(t, DuckdbType::Decimal {precision:p,..} if *p - lhs <= digits + 1)
    });
    if !declared && !rows.iter().flatten().all(|x| x.abs() <= limit) {
        return Err(invalid());
    }
    let factor = format!("0.{:0width$}", 1, width = usize::from(scale));
    let source = format!(
        "CAST(CAST(sqlbabel.decimal_quotient_v2('#{site}', {left}, {right}, {shift}, true) AS DECIMAL(38,0)) * {factor} AS DECIMAL({precision},{scale}))"
    );
    if !matches_formula(node, &source)? {
        return Err(invalid());
    }
    let width = if scale == MIN_ADJUSTED_SCALE && lhs == 0 {
        MAX_DECIMAL_PRECISION
    } else {
        MAX_DECIMAL_PRECISION - shift
    };
    let sql = format!(
        "CASE WHEN `{a}` IS NULL THEN NULL WHEN `{b}` = 0 THEN RAISE_ERROR('sqlbabel:100051#{site}: Division by zero') ELSE CAST(CAST(`{a}` AS DECIMAL({width},{lhs})) / CAST(`{b}` AS DECIMAL(38,{rhs})) AS DECIMAL({precision},{scale})) END"
    );
    Ok((sql, ty))
}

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
    if case.is_null() && args[2]["cast"]["this"].get("function").is_none() {
        let _rule = log.rule(ARITHMETIC_RULE);
        return plain_division(node, args, input, site);
    }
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
