//! Arithmetic calls and infix operators share DuckDB's result type and overflow boundary.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::exact_decimal_divide::exact_decimal_divide;
use sqlbabel_blocks::blocks::models::Divisor;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, cast_type, guard_failure, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::expressions::operators::{Arithmetic, decimal_type};
use crate::duckdb::conversion::_helpers::support::tree::outside;
use crate::duckdb::conversion::constants::{ARITHMETIC_RULE, BITWISE_RULE, INT64_DECIMAL_WIDTH};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

/// Match every operation of the integer quotient before narrowing both sides to BIGINT.
pub(super) fn guarded_quotient(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let case = &node["paren"]["this"]["case"];
    let checks = &case["whens"][0][0]["or"];
    let left = &checks["left"]["is_null"]["this"]["cast"];
    let right = &checks["right"]["is_null"]["this"]["function"];
    let Ok((op, [arg, zero])) = scalar(right) else {
        return Ok(None);
    };
    let Some(n) = integer(&left["this"]) else {
        return Ok(None);
    };
    if !matches!(op.as_str(), "nullif") || integer(zero) != Some(0) || arg.get("column").is_none() {
        return Ok(None);
    }
    let DuckdbType::Decimal {
        precision: p,
        scale: 0,
    } = target_type(&left["to"])?
    else {
        return Ok(None);
    };
    let (
        key,
        DuckdbType::Decimal {
            precision: q,
            scale: s,
        },
    ) = bound_column(&arg["column"], input)?
    else {
        return Ok(None);
    };
    let Ok(result @ DuckdbType::Decimal { precision, scale }) =
        target_type(&case["else_"]["cast"]["to"])
    else {
        return Ok(None);
    };
    let Some(message) = guard_failure(&case["whens"][1][1])? else {
        return Ok(None);
    };
    let shift = s + scale + 1;
    if p + shift > INT64_DECIMAL_WIDTH
        || q > INT64_DECIMAL_WIDTH
        || n.unsigned_abs() >= 10_u64.pow(u32::from(p))
        || precision - scale < p + s
    {
        return Ok(None);
    }
    let a = format!("CAST({n} AS DECIMAL({p},0))");
    let b = format!("nullif({}, 0)", qualified(&arg["column"])?);
    let ty = SnowflakeType::Number { precision, scale };
    let Ok((value, false)) = exact_decimal_divide(
        (&a, p, 0),
        (&b, q, s),
        (ty, false, Divisor::Guarded),
        &ProvenanceLog::default(),
    ) else {
        return Ok(None);
    };
    let message = literal(message)?;
    let error = raised(message);
    let expected = format!(
        "(CASE WHEN {a} IS NULL OR {b} IS NULL THEN NULL WHEN {b} = 0 THEN {error} ELSE {value} END)"
    );
    if !matches_formula(node, &expected)? {
        return Ok(None);
    }
    let _rule = log.rule(ARITHMETIC_RULE);
    let numerator = n * 10_i64.pow(u32::from(shift));
    let factor = 10_i64.pow(u32::from(s));
    let unit = format!("0.{}1", "0".repeat(usize::from(scale)));
    let spelling = cast_type(result, result)?;
    let divisor = format!("NULLIF(CAST(`{key}` * {factor} AS BIGINT), 0L)");
    let failure = string_literal(message);
    Ok(Some((
        format!(
            "CASE WHEN {divisor} = 0L THEN RAISE_ERROR({failure}) ELSE CAST(CAST(({numerator}L DIV {divisor}) AS DECIMAL({INT64_DECIMAL_WIDTH},0)) * {unit} AS {spelling}) END"
        ),
        result,
    )))
}

/// RINT preserves signed zeros, infinities and doubles beyond the BIGINT range of FLOOR and CEIL.
fn integral_double(name: &str, x: &str) -> String {
    let nearest = format!("RINT({x})");
    match name {
        "floor" => format!("IF({nearest} > {x}, {nearest} - 1D, {nearest})"),
        "ceil" | "ceiling" => format!("IF({nearest} < {x}, -(-{nearest} - 1D), {nearest})"),
        "trunc" => {
            format!("IF(ABS({nearest}) > ABS({x}), SIGN({x}) * (ABS({nearest}) - 1D), {nearest})")
        }
        "round" => format!(
            "IF(ABS({x} - {nearest}) = 0.5D AND ABS({nearest}) < ABS({x}), {nearest} + SIGN({x}), {nearest})"
        ),
        _ => nearest,
    }
}

pub(super) fn double_call(name: &str, x: &str, ty: DuckdbType) -> Result<String, Refusal> {
    cast_type(ty, DuckdbType::Double)?;
    let value = format!("CAST({x} AS DOUBLE)");
    if matches!(name, "sqrt") {
        return Ok(format!("SQRT({value})"));
    }
    if matches!(name, "degrees" | "radians") {
        let factor = if matches!(name, "degrees") {
            180.0 / std::f64::consts::PI
        } else {
            std::f64::consts::PI / 180.0
        };
        return Ok(format!("({value} * {factor:?}D)"));
    }
    let up = integral_double("ceil", &format!("ABS({value})"));
    Ok(format!(
        "IF({value} = 0 OR ABS({value}) >= CAST('Infinity' AS DOUBLE), {value}, SIGN({value}) * ({up} + {up} % 2D))"
    ))
}

pub(super) fn rounding(
    name: &str,
    x: &str,
    ty: DuckdbType,
    places: u8,
) -> Result<(String, DuckdbType), Refusal> {
    use DuckdbType::{Decimal, Double, Signed};
    match ty {
        Signed { .. } if matches!(name, "ceil" | "ceiling" | "floor") => {
            Ok((format!("CAST({x} AS DOUBLE)"), Double))
        }
        Signed { .. } => Ok((x.to_owned(), ty)),
        Decimal { scale, .. } if places >= scale => Ok((x.to_owned(), ty)),
        Decimal { precision, .. } => {
            let result = Decimal {
                precision,
                scale: places,
            };
            let spelling = cast_type(result, result)?;
            let body = match name {
                "ceil" | "ceiling" => format!("CEIL({x})"),
                "floor" => format!("FLOOR({x})"),
                "trunc" => format!("IF({x} < 0, CEIL({x}), FLOOR({x}))"),
                "round" => format!("ROUND({x}, {places})"),
                _ => format!("BROUND({x}, {places})"),
            };
            Ok((format!("CAST({body} AS {spelling})"), result))
        }
        Double if places == 0 => Ok((integral_double(name, x), Double)),
        Double if places <= f64::DIGITS as u8 => {
            let factor = format!("{}D", 10_u64.pow(u32::from(places)));
            let scaled = format!("({x} * {factor})");
            let rounded = integral_double(name, &scaled);
            Ok((
                format!(
                    "IF(ABS({scaled}) = CAST('Infinity' AS DOUBLE), {x}, {rounded} / {factor})"
                ),
                Double,
            ))
        }
        _ => Err(outside(
            name,
            "unsupported rounding type or scale".to_owned(),
        )),
    }
}

/// Spark masks shift counts and wraps. DuckDB rejects negative operands and overflow on left shift.
fn shift(kind: &str, x: &str, n: &str, ty: DuckdbType) -> Result<(String, DuckdbType), Refusal> {
    let spelling = cast_type(ty, ty)?;
    let max = if ty == DuckdbType::INTEGER {
        i64::from(i32::MAX)
    } else {
        i64::MAX
    };
    let width = max.ilog2() + 2;
    let count = format!("CAST({n} AS INT)");
    let body = if matches!(kind, "bitwise_right_shift") {
        format!("WHEN {n} < 0 OR {n} >= {width} THEN 0 ELSE SHIFTRIGHT({x}, {count})")
    } else {
        let overflow = format!("CAST({} AS {spelling})", i128::from(max) + 1);
        format!(
            "WHEN {x} < 0 OR {n} < 0 THEN {overflow} WHEN {x} = 0 THEN 0 WHEN {n} >= {width} THEN {overflow} WHEN {x} > SHIFTRIGHT({max}L, {count}) THEN {overflow} ELSE SHIFTLEFT({x}, {count})"
        )
    };
    Ok((
        format!("CASE WHEN {x} IS NULL OR {n} IS NULL THEN NULL {body} END"),
        ty,
    ))
}

/// Euclid needs at most 92 steps; decimal magnitudes accommodate the minimum BIGINT.
pub(super) fn common_factor(name: &str, left: &str, right: &str) -> String {
    let a = format!("ABS(CAST({left} AS DECIMAL(19,0)))");
    let b = format!("ABS(CAST({right} AS DECIMAL(19,0)))");
    let gcd = format!(
        "AGGREGATE(SEQUENCE(1, 92), ARRAY({a}, {b}), (p, i) -> IF(p[1] = 0, p, ARRAY(p[1], p[0] % p[1])), p -> CAST(p[0] AS BIGINT))"
    );
    let result = if matches!(name, "lcm" | "least_common_multiple") {
        format!("IF({left} = 0 OR {right} = 0, 0L, ({a} DIV {gcd}) * CAST({b} AS BIGINT))")
    } else {
        gcd
    };
    format!("IF({left} IS NULL OR {right} IS NULL, NULL, {result})")
}

/// ANSI division raises on zero. The string representation distinguishes -0 from +0.
fn quotient(x: &str, y: &str) -> String {
    format!(
        "CASE WHEN {x} IS NULL OR {y} IS NULL THEN NULL WHEN {y} <> 0 THEN ({x} / {y}) WHEN {x} = 0 OR ISNAN({x}) THEN CAST('NaN' AS DOUBLE) WHEN ({x} < 0) <> (CAST({y} AS STRING) LIKE '-%') THEN CAST('-Infinity' AS DOUBLE) ELSE CAST('Infinity' AS DOUBLE) END"
    )
}

pub(super) fn arithmetic(
    kind: &str,
    (left, a): &(String, DuckdbType),
    (right, b): &(String, DuckdbType),
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    use DuckdbType::{Decimal, Double};
    let integers = a == b && matches!(*a, DuckdbType::INTEGER | DuckdbType::BIGINT);
    if integers && matches!(kind, "bitwise_left_shift" | "bitwise_right_shift") {
        let _rule = log.rule(BITWISE_RULE);
        return shift(kind, left, right, *a);
    }
    let _rule = log.rule(ARITHMETIC_RULE);
    if matches!(kind, "add" | "sub" | "mul" | "multiply")
        && matches!(
            (*a, *b),
            (
                Double,
                DuckdbType::INTEGER | DuckdbType::BIGINT | Decimal { .. }
            ) | (
                DuckdbType::INTEGER | DuckdbType::BIGINT | Decimal { .. },
                Double
            )
        )
    {
        cast_type(*a, Double)?;
        cast_type(*b, Double)?;
        let symbol = match kind {
            "add" => "+",
            "sub" => "-",
            _ => "*",
        };
        return Ok((
            format!("(CAST({left} AS DOUBLE) {symbol} CAST({right} AS DOUBLE))"),
            Double,
        ));
    }
    let (symbol, op) = match kind {
        "add" => ("+", Arithmetic::Add),
        "sub" | "subtract" => ("-", Arithmetic::Subtract),
        "mul" | "multiply" => ("*", Arithmetic::Multiply),
        "divide" if integers => {
            let ty = cast_type(*a, *a)?;
            return Ok((format!("CAST(({left} DIV {right}) AS {ty})"), *a));
        }
        "divide" if *a == Double && *b == Double => {
            return Ok((format!("({left} / {right})"), Double));
        }
        "mod"
            if matches!(*a, DuckdbType::INTEGER | DuckdbType::BIGINT)
                && matches!(*b, DuckdbType::INTEGER | DuckdbType::BIGINT) =>
        {
            let (ty, min) = if *a == DuckdbType::INTEGER && *b == DuckdbType::INTEGER {
                (DuckdbType::INTEGER, i64::from(i32::MIN))
            } else {
                (DuckdbType::BIGINT, i64::MIN)
            };
            return Ok((
                format!("IF({left} = {min} AND {right} = -1, (-{left}), ({left} % {right}))"),
                ty,
            ));
        }
        "mod" if a == b && matches!(a, Decimal { .. }) => {
            return Ok((format!("({left} % {right})"), *a));
        }
        "mod" if *a == Double && *b == Double => {
            return Ok((
                format!(
                    "IF({left} IS NOT NULL AND {right} = 0, CAST('NaN' AS DOUBLE), ({left} % {right}))"
                ),
                Double,
            ));
        }
        "div" | "fdiv" | "fmod" if a.is_numeric() && b.is_numeric() => {
            cast_type(*a, Double)?;
            cast_type(*b, Double)?;
            let x = format!("CAST({left} AS DOUBLE)");
            let y = format!("CAST({right} AS DOUBLE)");
            if kind == "div" && log.step_calls() {
                // Bind both operands outside the lambda: a nested quotient would
                // otherwise duplicate each aggregate at every branch of the guard.
                let result = quotient("q.x", "q.y");
                return Ok((
                    format!("transform(array(named_struct('x', {x}, 'y', {y})), q -> {result})[0]"),
                    Double,
                ));
            }
            let q = quotient(&x, &y);
            if matches!(kind, "div") {
                return Ok((q, Double));
            }
            let floor = integral_double("floor", &q);
            return Ok((
                if matches!(kind, "fmod") {
                    format!("({x} - {y} * {floor})")
                } else {
                    floor
                },
                Double,
            ));
        }
        _ => return Err(outside(kind, "unsupported arithmetic operator".to_owned())),
    };
    let sql = format!("({left} {symbol} {right})");
    match (*a, *b) {
        (DuckdbType::Date, DuckdbType::Date) if matches!(op, Arithmetic::Subtract) => Ok((
            format!("(CAST(UNIX_DATE({left}) AS BIGINT) - UNIX_DATE({right}))"),
            DuckdbType::BIGINT,
        )),
        (DuckdbType::INTEGER | DuckdbType::BIGINT | Double, _) if a == b => Ok((sql, *a)),
        (DuckdbType::INTEGER, DuckdbType::BIGINT) | (DuckdbType::BIGINT, DuckdbType::INTEGER) => {
            Ok((sql, DuckdbType::BIGINT))
        }
        (Decimal { precision: p, .. }, Decimal { precision: q, .. })
            if p.max(q) <= INT64_DECIMAL_WIDTH =>
        {
            let ty = decimal_type(op, *a, *b);
            let spelling = cast_type(ty, ty)?;
            Ok((format!("CAST({sql} AS {spelling})"), ty))
        }
        _ => Err(outside(
            kind,
            format!("no exact Databricks arithmetic for {a:?} and {b:?}"),
        )),
    }
}
