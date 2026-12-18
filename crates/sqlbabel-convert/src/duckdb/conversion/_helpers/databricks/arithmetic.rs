//! Arithmetic calls and infix operators share DuckDB's result type and overflow boundary.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::cast_type;
use crate::duckdb::conversion::_helpers::expressions::operators::{Arithmetic, decimal_type};
use crate::duckdb::conversion::_helpers::support::tree::outside;
use crate::duckdb::conversion::constants::{ARITHMETIC_RULE, BITWISE_RULE, INT64_DECIMAL_WIDTH};
use crate::duckdb::conversion::models::DuckdbType;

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
    if matches!(kind, "mul" | "multiply")
        && matches!(
            (*a, *b),
            (Double, DuckdbType::INTEGER | Decimal { .. })
                | (DuckdbType::INTEGER | Decimal { .. }, Double)
        )
    {
        cast_type(*a, Double)?;
        cast_type(*b, Double)?;
        return Ok((
            format!("(CAST({left} AS DOUBLE) * CAST({right} AS DOUBLE))"),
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
        "mod" if integers => {
            let min = if *a == DuckdbType::INTEGER {
                i64::from(i32::MIN)
            } else {
                i64::MIN
            };
            return Ok((
                format!("IF({left} = {min} AND {right} = -1, (-{left}), ({left} % {right}))"),
                *a,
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
