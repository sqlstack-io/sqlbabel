//! Exact ratios of scale-two decimals with explicit zero and NULL policies.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::exact_decimal_divide::exact_decimal_divide;
use sqlbabel_blocks::blocks::models::Divisor;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::duckdb::conversion::_helpers::databricks::expressions::{bound_column, guard_failure};
use crate::duckdb::conversion::_helpers::databricks::moments::{
    matches_formula, partition, qualified,
};
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::constants::{ARITHMETIC_RULE, WINDOW_RULE};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn guarded(
    left: (&str, u8),
    right: (&str, u8),
    failure: &Value,
) -> Result<Option<String>, Refusal> {
    let (x, p) = left;
    let (y, q) = right;
    let Some(message) = guard_failure(failure)? else {
        return Ok(None);
    };
    let error = raised(literal(message)?);
    let ty = SnowflakeType::Number {
        precision: p + 8,
        scale: 8,
    };
    let Ok((value, false)) = exact_decimal_divide(
        (x, p, 2),
        (y, q, 2),
        (ty, false, Divisor::Guarded),
        &ProvenanceLog::default(),
    ) else {
        return Ok(None);
    };
    Ok(Some(format!(
        "(CASE WHEN {x} IS NULL OR {y} IS NULL THEN NULL WHEN {y} = 0 THEN {error} ELSE {value} END)"
    )))
}

/// DECIMAL(30,2) / DECIMAL(38,2) leaves exactly eight places after the precision cap.
pub(super) fn decimal_ratio(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let case = &node["paren"]["this"]["case"];
    let test = &case["whens"][0][0];
    let ratio = test.get("or");
    let column = &ratio.map_or(test, |or| &or["left"])["is_null"]["this"]["column"];
    let Ok((
        a,
        DuckdbType::Decimal {
            precision: p @ (10 | 18),
            scale: 2,
        },
    )) = bound_column(column, input)
    else {
        return Ok(None);
    };
    let x = qualified(column)?;
    let (expected, sql, precision) = if let Some(or) = ratio {
        let Some(window) =
            or.pointer("/right/is_null/this/function/args/0/cast/this/window_function")
        else {
            return Ok(None);
        };
        let (source, target) = partition(Some(window), input)?;
        let q = p + 12;
        let y = format!("nullif(CAST(sum({x}){source} AS DECIMAL({q},2)), 0)");
        let Some(expected) = guarded((&x, p), (&y, q), &case["whens"][1][1])? else {
            return Ok(None);
        };
        (
            expected,
            format!(
                "CAST(`{a}` AS DECIMAL(30,2)) / NULLIF(SUM(CAST(`{a}` AS DECIMAL(38,2))){target}, 0)"
            ),
            p + 8,
        )
    } else {
        let test = &case["whens"][1][0];
        let eq = test.get("or").map_or(test, |or| &or["left"]);
        let arg = &eq["eq"]["left"];
        let (guard, result, condition, value, precision) = if let Some(col) = arg.get("column") {
            let (
                b,
                DuckdbType::Decimal {
                    precision: 10,
                    scale: 2,
                },
            ) = bound_column(col, input)?
            else {
                return Ok(None);
            };
            let y = qualified(col)?;
            let Some(value) = guarded(
                (&x, p),
                (&y, 10),
                &case["else_"]["paren"]["this"]["case"]["whens"][1][1],
            )?
            else {
                return Ok(None);
            };
            let (guard, condition) = if test.get("or").is_some() {
                (
                    format!("{y} = 0 OR {y} IS NULL"),
                    format!("`{b}` = 0 OR `{b}` IS NULL"),
                )
            } else {
                (format!("{y} = 0"), format!("`{b}` = 0"))
            };
            (
                guard,
                value,
                condition,
                format!("CAST(`{a}` AS DECIMAL(30,2)) / CAST(`{b}` AS DECIMAL(38,2))"),
                p + 8,
            )
        } else if arg.get("null").is_some() {
            (
                "NULL = 0 OR NULL IS NULL".to_owned(),
                format!("CAST(NULL AS DECIMAL({},8))", p + 6),
                "TRUE".to_owned(),
                "NULL".to_owned(),
                p + 6,
            )
        } else if let Some(n @ 1..=9) = integer(&arg["cast"]["this"]) {
            let y = format!("CAST({n} AS DECIMAL(1,0))");
            let ty = SnowflakeType::Number {
                precision: p + 6,
                scale: 8,
            };
            let Ok((value, false)) = exact_decimal_divide(
                (&x, p, 2),
                (&y, 1, 0),
                (ty, false, Divisor::Literal(&n.to_string())),
                &ProvenanceLog::default(),
            ) else {
                return Ok(None);
            };
            (
                format!("{y} = 0"),
                value,
                "FALSE".to_owned(),
                format!("CAST(`{a}` AS DECIMAL(30,2)) / CAST({n} AS DECIMAL(38,2))"),
                p + 6,
            )
        } else {
            return Ok(None);
        };
        (
            format!(
                "(CASE WHEN {x} IS NULL THEN NULL WHEN {guard} THEN CAST(0 AS DECIMAL({precision},8)) ELSE {result} END)"
            ),
            format!("CASE WHEN `{a}` IS NULL THEN NULL WHEN {condition} THEN 0 ELSE {value} END"),
            precision,
        )
    };
    if !matches_formula(node, &expected)? {
        return Ok(None);
    }
    let _rule = log.rule(if ratio.is_some() {
        WINDOW_RULE
    } else {
        ARITHMETIC_RULE
    });
    Ok(Some((
        format!("CAST({sql} AS DECIMAL({precision},8))"),
        DuckdbType::Decimal {
            precision,
            scale: 8,
        },
    )))
}
