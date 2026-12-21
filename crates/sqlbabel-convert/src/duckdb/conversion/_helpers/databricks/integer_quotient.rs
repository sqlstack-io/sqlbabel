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

/// Shift a large divisor exactly before the single six-place rounding step.
fn wide_division(
    input: &Input,
    (a, lhs): (&str, u8),
    (b, rhs): (&str, u8),
    scale: u8,
) -> Option<String> {
    let values = |name: &str| {
        input
            .cast_values
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v)
    };
    let left = values(a)?;
    let right = values(b)?;
    let threshold = 10_f64.powi(i32::from(MAX_DECIMAL_PRECISION / 2));
    if left.len() != right.len()
        || left
            .iter()
            .zip(right)
            .any(|(x, y)| x.is_some() && !y.is_some_and(|v| v.abs() >= threshold))
    {
        return None;
    }
    match (lhs, scale) {
        (0, 6) => Some(format!(
            "CAST(`{a}` AS DECIMAL(38,0)) / CAST(`{b}` AS DECIMAL(38,{rhs}))"
        )),
        (10, 12) => Some(format!(
            "CAST(CAST(`{a}` AS DECIMAL(38,10)) / CAST(CONCAT(CAST(`{b}` AS STRING), 'E-6') AS DECIMAL(38,{})) AS DECIMAL(26,6)) * 0.000001",
            rhs + MIN_ADJUSTED_SCALE
        )),
        _ => None,
    }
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
    let division = if declared || rows.iter().flatten().all(|x| x.abs() <= limit) {
        format!("CAST(`{a}` AS DECIMAL({width},{lhs})) / CAST(`{b}` AS DECIMAL(38,{rhs}))")
    } else if precision == MAX_DECIMAL_PRECISION {
        wide_division(input, (&a, lhs), (&b, rhs), scale).ok_or_else(invalid)?
    } else {
        return Err(invalid());
    };
    let sql = format!(
        "CASE WHEN `{a}` IS NULL THEN NULL WHEN `{b}` = 0 THEN RAISE_ERROR('sqlbabel:100051#{site}: Division by zero') ELSE CAST({division} AS DECIMAL({precision},{scale})) END"
    );
    Ok((sql, ty))
}

fn guarded_operand(value: &Value, input: &Input) -> Result<(String, String), Refusal> {
    if let Some(sub) = value.pointer("/cast/this/paren/this/sub") {
        let left = &sub["left"]["cast"]["this"]["column"];
        let right = &sub["right"]["cast"]["this"]["column"];
        let a = bounded_integer(left, input)?;
        let b = bounded_integer(right, input)?;
        return Ok((
            format!(
                "CAST((CAST({} AS DECIMAL(38,0)) - CAST({} AS DECIMAL(38,0))) AS DECIMAL(38,0))",
                qualified(left)?,
                qualified(right)?
            ),
            format!("(CAST(`{a}` AS DECIMAL(38,0)) - CAST(`{b}` AS DECIMAL(38,0)))"),
        ));
    }
    let column = &value["column"];
    Ok((
        qualified(column)?,
        format!("`{}`", bounded_integer(column, input)?),
    ))
}

/// Drop the sort only after matching a full frame over a bounded integer sum.
fn ratio_divisor(
    divisor: &Value,
    input: &Input,
    x: &str,
    a: &str,
) -> Result<(String, String), Refusal> {
    let (expected, target) = if let Some(over) = divisor.pointer(
        "/subscript/this/function/args/0/array/expressions/0/cast/this/window_function/over",
    ) {
        let group = &over["partition_by"][0]["column"];
        let order = &over["order_by"][0]["this"]["column"];
        let (key, DuckdbType::Varchar) = bound_column(group, input)? else {
            return Err(outside("div", "expected a text partition".to_owned()));
        };
        bounded_integer(order, input)?;
        let source = format!(
            " OVER (PARTITION BY {} ORDER BY {} ASC NULLS LAST ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING)",
            qualified(group)?,
            qualified(order)?
        );
        (
            format!(
                "list_transform([CAST(sum({x}){source} AS DECIMAL(38,0))], lambda zero_tested: nullif(zero_tested, 0))[1]"
            ),
            format!(" OVER (PARTITION BY `{key}`)"),
        )
    } else {
        let window = divisor["function"]["args"][0]["cast"]["this"]
            .get("window_function")
            .ok_or_else(|| outside("div", "expected a partition sum".to_owned()))?;
        let (source, target) = partition(Some(window), input)?;
        (
            format!("nullif(CAST(sum({x}){source} AS DECIMAL(38,0)), 0)"),
            target,
        )
    };
    Ok((
        expected,
        format!("NULLIF(SUM(CAST({a} AS DECIMAL(38,0))){target}, 0)"),
    ))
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
    let divisor = &args[2]["cast"]["this"];
    if case.is_null() && divisor.get("function").is_none() && divisor.get("subscript").is_none() {
        let _rule = log.rule(ARITHMETIC_RULE);
        return plain_division(node, args, input, site);
    }
    let (x, a) = guarded_operand(&args[1]["cast"]["this"], input)?;
    let ratio = case.is_null();
    let _rule = log.rule(if ratio { WINDOW_RULE } else { ARITHMETIC_RULE });
    let (y, b) = if ratio {
        ratio_divisor(divisor, input, &x, &a)?
    } else {
        guarded_operand(divisor, input)?
    };
    let source = format!(
        "CAST(CAST(sqlbabel.decimal_quotient_v2('#{site}', CAST({x} AS HUGEINT), CAST({y} AS HUGEINT), 6, true) AS DECIMAL(38,0)) * 0.000001 AS DECIMAL(38,6))"
    );
    let division =
        format!("CAST(CAST({a} AS DECIMAL(38,0)) / CAST({b} AS DECIMAL(38,0)) AS DECIMAL(38,6))");
    let (expected, sql) = if ratio {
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
                "CASE WHEN {a} IS NULL THEN NULL WHEN {} THEN CAST(0 AS DECIMAL(38,6)) ELSE {division} END",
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
