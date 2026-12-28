//! Operators and their functions: arithmetic, division, comparisons, logic, NULL tests, `BETWEEN`, `IN` and `CASE`.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::dispatch::expression;
use crate::clickhouse::conversion::_helpers::expressions::literals::{
    condition, float_constant, integer_constant, predicate, raise, typed_integer,
};
use crate::clickhouse::conversion::_helpers::functions::numbers::may_be_nan;
use crate::clickhouse::conversion::_helpers::support::integers::{
    as_duckdb, holding_type, integer_literal, narrowed, range_of, wrapped_constant,
};
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{
    field, flag, list, node_kind, outside, outside_function, refused, understood,
};
use crate::clickhouse::conversion::_helpers::support::typing::{
    arithmetic_type, coerced, supertype,
};
use crate::clickhouse::conversion::constants::{
    ARITHMETIC_RULE, COMPARISON_RULE, CONDITIONAL_RULE, DIVISION_ERROR, DIVISION_RULE,
    INTEGER_DIVISION, LOGIC_RULE, MAX_DECIMAL_PRECISION, MAX_INTEGER_BITS, MEMBERSHIP_RULE,
    NULL_RULE, REMAINDER,
};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted, Literal};

/// The largest integer every double holds exactly, 2^53.
const EXACT_DOUBLE_INTEGER: i128 = 1 << 53;

/// The two operands of a binary node.
pub(crate) fn operands(
    kind: &str,
    payload: &Value,
    site: Site<'_>,
) -> Result<(Emitted, Emitted), Refusal> {
    let binary = understood(payload, kind, &["left", "right"])?;
    Ok((
        expression(field(binary, "left"), site)?,
        expression(field(binary, "right"), site)?,
    ))
}

/// A NULL of type `Nullable(Nothing)`, what most operators give when an operand is a bare NULL.
pub(crate) fn nothing() -> Emitted {
    Emitted::typed("NULL".to_owned(), ClickHouseType::Nothing, true)
}

/// `value`'s type for arithmetic: a `Bool` as the `UInt8` ClickHouse stores.
fn numeric(value: &Emitted) -> ClickHouseType {
    match value.data_type {
        ClickHouseType::Bool => ClickHouseType::integer(false, 8),
        ref data_type => data_type.clone(),
    }
}

/// `left symbol right` for `+`, `-` or `*`: integers exactly in ClickHouse's widened type, wrapping at 64 bits; floats in `Float64`; decimals in ClickHouse's decimal type, raising on overflow.
pub(crate) fn arithmetic(
    (symbol, kind): (&str, &str),
    (left, right): (Emitted, Emitted),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if left.data_type == ClickHouseType::Nothing || right.data_type == ClickHouseType::Nothing {
        return Ok(nothing());
    }
    let nullable = left.nullable || right.nullable;
    let (left_type, right_type) = (numeric(&left), numeric(&right));
    if matches!(left_type, ClickHouseType::Decimal { .. })
        || matches!(right_type, ClickHouseType::Decimal { .. })
    {
        return decimal_arithmetic(symbol, kind, (&left, &right), site);
    }
    let Some(result) = arithmetic_type(symbol, &left_type, &right_type) else {
        return Err(outside(
            kind,
            format!(
                "no rule computes {} {symbol} {}",
                left.data_type.written(),
                right.data_type.written()
            ),
        ));
    };
    let _rule = site.log.rule(ARITHMETIC_RULE);
    if result.is_float() {
        if let (Some(x), Some(y)) = (float_value(&left), float_value(&right)) {
            return Ok(float_constant(match symbol {
                "+" => x + y,
                "-" => x - y,
                _ => x * y,
            }));
        }
        let sql = format!("({} {symbol} {})", as_double(&left), as_double(&right));
        return Ok(Emitted::typed(sql, result, nullable));
    }
    let (Some(left_range), Some(right_range)) = (range_of(&left), range_of(&right)) else {
        return Err(outside(kind, "no rule bounds these integers".to_owned()));
    };
    let exact = match symbol {
        "+" => Some((left_range.0 + right_range.0, left_range.1 + right_range.1)),
        "-" => Some((left_range.0 - right_range.1, left_range.1 - right_range.0)),
        _ => product_range(left_range, right_range),
    };
    if let (Some(x), Some(y)) = (integer_literal(&left), integer_literal(&right))
        && let Some(value) = match symbol {
            "+" => x.checked_add(y),
            "-" => x.checked_sub(y),
            _ => x.checked_mul(y),
        }
        && let Some(value) = wrapped_constant(value, &result)
    {
        return Ok(typed_integer(value, result));
    }
    let Some((exact, working)) = exact.and_then(|exact| Some((exact, holding_type(exact)?))) else {
        return Err(outside(
            kind,
            format!(
                "the exact result of {} {symbol} {} may need more than 128 bits",
                left.data_type.written(),
                right.data_type.written()
            ),
        ));
    };
    let sql = format!(
        "{} {symbol} {}",
        as_duckdb(&left, working),
        beside(&right, working)
    );
    integer_result((&sql, working), exact, (result, nullable), kind)
}

/// An integer `wide` of DuckDB type `working` whose exact values lie in `exact`, as ClickHouse's `result` holds it.
pub(crate) fn integer_result(
    (wide, working): (&str, &str),
    exact: (i128, i128),
    (result, nullable): (ClickHouseType, bool),
    kind: &str,
) -> Result<Emitted, Refusal> {
    let (low, high) = result
        .range()
        .ok_or_else(|| refused(kind, "the result is no integer".to_owned()))?;
    let fits = low <= exact.0 && exact.1 <= high;
    let Some(sql) = narrowed((&format!("({wide})"), working), exact, &result) else {
        return Err(outside(
            kind,
            "no rule wraps this result as ClickHouse does".to_owned(),
        ));
    };
    Ok(Emitted {
        bounds: fits.then_some(exact),
        ..Emitted::typed(sql, result, nullable)
    })
}

/// `value` as the right operand beside one of DuckDB type `working`: as it is where DuckDB's promotion already gives `working`, else cast.
fn beside(value: &Emitted, working: &str) -> String {
    let narrower = match (value.data_type.bits(), working) {
        (_, _) if integer_literal(value).is_some() => true,
        (Some(bits), "BIGINT") => bits < MAX_INTEGER_BITS,
        (Some(bits), "HUGEINT") => bits <= MAX_INTEGER_BITS,
        _ => false,
    };
    match narrower && value.data_type != ClickHouseType::Bool {
        true => as_duckdb(value, value.data_type.duckdb_name().as_str()),
        false => as_duckdb(value, working),
    }
}

/// The least and greatest products of two ranges, `None` past 127 bits.
fn product_range(left: (i128, i128), right: (i128, i128)) -> Option<(i128, i128)> {
    let products = [
        left.0.checked_mul(right.0)?,
        left.0.checked_mul(right.1)?,
        left.1.checked_mul(right.0)?,
        left.1.checked_mul(right.1)?,
    ];
    Some((*products.iter().min()?, *products.iter().max()?))
}

/// The value of a number constant as a double, when it is one a double holds exactly.
pub(crate) fn float_value(value: &Emitted) -> Option<f64> {
    match value.literal {
        Some(Literal::Float(bits)) => Some(f64::from_bits(bits)),
        Some(Literal::Integer(number)) if number.abs() <= EXACT_DOUBLE_INTEGER => {
            Some(number as f64)
        }
        _ => None,
    }
}

/// `value` as a DuckDB DOUBLE, as ClickHouse converts a number to `Float64`: an integer constant as its digits, which DuckDB reads beside a DOUBLE.
pub(crate) fn as_double(value: &Emitted) -> String {
    match (&value.literal, &value.data_type) {
        (Some(Literal::Integer(number)), _) if number.abs() <= EXACT_DOUBLE_INTEGER => {
            match *number < 0 {
                true => format!("({number})"),
                false => number.to_string(),
            }
        }
        (_, ClickHouseType::Float64) => value.sql.clone(),
        _ => format!("CAST({} AS DOUBLE)", value.sql),
    }
}

/// Decimal `+`, `-` or `*`: the larger operand's precision, the scale `+` and `-` keep and `*` adds; an overflow raises in both engines.
fn decimal_arithmetic(
    symbol: &str,
    kind: &str,
    (left, right): (&Emitted, &Emitted),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let as_decimal = |data_type: &ClickHouseType| match *data_type {
        ClickHouseType::Decimal { precision, scale } => Some((precision, scale, true)),
        ClickHouseType::Integer { bits, signed } if bits <= MAX_INTEGER_BITS => Some((
            match (bits, signed) {
                (8, _) => 3,
                (16, _) => 5,
                (32, _) => 10,
                (_, true) => 19,
                (_, false) => 20,
            },
            0,
            false,
        )),
        ClickHouseType::Bool => Some((3, 0, false)),
        _ => None,
    };
    let (Some(left_decimal), Some(right_decimal)) =
        (as_decimal(&left.data_type), as_decimal(&right.data_type))
    else {
        return Err(outside(
            kind,
            format!(
                "no rule computes {} {symbol} {}",
                left.data_type.written(),
                right.data_type.written()
            ),
        ));
    };
    let declared = |decimal: (u8, u8, bool)| match decimal.2 {
        true => decimal.0,
        false => 0,
    };
    let precision = declared(left_decimal).max(declared(right_decimal));
    let scale = match symbol {
        "*" => left_decimal.1 + right_decimal.1,
        _ => left_decimal.1.max(right_decimal.1),
    };
    let wide = match symbol {
        "*" => left_decimal.0 + right_decimal.0,
        _ => (left_decimal.0 - left_decimal.1).max(right_decimal.0 - right_decimal.1) + scale + 1,
    };
    if scale > precision || wide > MAX_DECIMAL_PRECISION {
        return Err(outside(
            kind,
            format!("the decimal result may need {wide} digits, beyond the 38 DuckDB holds"),
        ));
    }
    let _rule = site.log.rule(ARITHMETIC_RULE);
    let result = ClickHouseType::Decimal { precision, scale };
    Ok(Emitted::typed(
        format!(
            "CAST({} {symbol} {} AS {})",
            left.sql,
            right.sql,
            result.duckdb_name()
        ),
        result,
        left.nullable || right.nullable,
    ))
}

/// `left / right`: always `Float64`, a zero divisor giving an infinity or NaN in both engines.
pub(crate) fn divide(
    kind: &str,
    (left, right): (Emitted, Emitted),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if left.data_type == ClickHouseType::Nothing || right.data_type == ClickHouseType::Nothing {
        return Ok(nothing());
    }
    let number = |value: &Emitted| {
        matches!(value.data_type.bits(), Some(bits) if bits <= 64)
            || value.data_type.is_float()
            || value.data_type == ClickHouseType::Bool
    };
    if !(number(&left) && number(&right)) {
        return Err(outside(
            kind,
            format!(
                "no rule divides {} by {}",
                left.data_type.written(),
                right.data_type.written()
            ),
        ));
    }
    let _rule = site.log.rule(DIVISION_RULE);
    if let (Some(x), Some(y)) = (float_value(&left), float_value(&right)) {
        return Ok(float_constant(x / y));
    }
    Ok(Emitted::typed(
        format!("({} / {})", as_double(&left), as_double(&right)),
        ClickHouseType::Float64,
        left.nullable || right.nullable,
    ))
}

/// What a zero divisor gives: ClickHouse's error, zero, or NULL.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ZeroDivisor {
    /// `intDiv` and `%` raise.
    Raises,
    /// `intDivOrZero` and `moduloOrZero` give 0.
    Zero,
    /// `intDivOrNull` and `moduloOrNull` give NULL.
    Null,
}

/// `intDiv(x, y)` of a `Float64` `x`: the quotient truncated to an `Int64`, raising where either is not finite or the quotient is outside `Int64`, a zero divisor included.
fn float_quotient(left: &Emitted, right: &Emitted, nullable: bool) -> Emitted {
    let (x, y) = (as_double(left), as_double(right));
    let quotient = format!("{x} / {y}");
    let mut tests: Vec<String> = Vec::new();
    for value in [left, right] {
        if value.bounds.is_none() {
            tests.push(format!("isfinite({})", as_double(value)));
        }
    }
    let result = ClickHouseType::integer(true, 64);
    let magnitude = left.bounds.map(|(low, high)| low.abs().max(high.abs()) + 1);
    let divisor_at_least_one = right
        .bounds
        .is_some_and(|(low, high)| low >= 1 || high <= -1);
    if !(divisor_at_least_one && magnitude.is_some_and(|magnitude| magnitude < 1i128 << 62)) {
        tests.push(format!("abs({quotient}) < 9223372036854775808"));
    }
    let truncated = format!("CAST(trunc({quotient}) AS BIGINT)");
    let sql = match tests.is_empty() {
        true => truncated,
        false => format!(
            "CASE WHEN NOT ({}) THEN {} ELSE {truncated} END",
            tests.join(" AND "),
            raise(DIVISION_ERROR, &result)
        ),
    };
    Emitted::typed(sql, result, nullable)
}

/// `intDiv` or `%` of integers, or `%` of floats: the quotient truncated toward zero and wrapped into ClickHouse's type, or the remainder with the dividend's sign.
pub(crate) fn integer_division(
    (operator, kind): (&str, &str),
    (left, right): (Emitted, Emitted),
    zero: ZeroDivisor,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if left.data_type == ClickHouseType::Nothing || right.data_type == ClickHouseType::Nothing {
        return Ok(nothing());
    }
    let nullable = left.nullable || right.nullable || zero == ZeroDivisor::Null;
    let (left_type, right_type) = (numeric(&left), numeric(&right));
    let _rule = site.log.rule(DIVISION_RULE);
    if operator == REMAINDER && (left_type.is_float() || right_type.is_float()) {
        if zero != ZeroDivisor::Raises
            || !(left_type.is_number() && right_type.is_number())
            || matches!(left_type, ClickHouseType::Decimal { .. })
            || matches!(right_type, ClickHouseType::Decimal { .. })
        {
            return Err(outside(
                kind,
                "no rule takes this float remainder".to_owned(),
            ));
        }
        let (x, y) = (as_double(&left), as_double(&right));
        return Ok(Emitted::typed(
            format!("({x} - trunc({x} / {y}) * {y})"),
            ClickHouseType::Float64,
            nullable,
        ));
    }
    if operator == INTEGER_DIVISION
        && zero == ZeroDivisor::Raises
        && left_type == ClickHouseType::Float64
        && right_type.is_number()
    {
        if nullable && (left.bounds.is_none() || right.bounds.is_none()) {
            return Err(outside(
                kind,
                "unbounded nullable floating quotient".to_owned(),
            ));
        }
        return Ok(float_quotient(&left, &right, nullable));
    }
    let result = arithmetic_type(operator, &left_type, &right_type)
        .filter(|result| result.bits().is_some())
        .ok_or_else(|| {
            outside(
                kind,
                format!(
                    "no rule divides {} by {}",
                    left.data_type.written(),
                    right.data_type.written()
                ),
            )
        })?;
    let (Some(dividend), Some(divisor)) = (range_of(&left), range_of(&right)) else {
        return Err(outside(kind, "no rule bounds these integers".to_owned()));
    };
    let magnitude = dividend.0.abs().max(dividend.1.abs());
    let exact = match (operator, divisor.0 < 0) {
        ("%", _) => {
            let limit = divisor
                .0
                .abs()
                .max(divisor.1.abs())
                .saturating_sub(1)
                .min(magnitude);
            (
                match dividend.0 < 0 {
                    true => -limit,
                    false => 0,
                },
                match dividend.1 > 0 {
                    true => limit,
                    false => 0,
                },
            )
        }
        (_, true) => (-magnitude, magnitude),
        (_, false) => (dividend.0.min(0), dividend.1.max(0)),
    };
    let working = holding_type((
        exact.0.min(dividend.0).min(divisor.0),
        exact.1.max(dividend.1).max(divisor.1),
    ))
    .unwrap_or("HUGEINT");
    let symbol = match operator {
        "%" => "%",
        _ => "//",
    };
    let quotient = format!(
        "{} {symbol} {}",
        as_duckdb(&left, working),
        beside(&right, working)
    );
    let mut guards: Vec<(String, String)> = Vec::new();
    let may_be_zero = divisor.0 <= 0 && 0 <= divisor.1;
    let right_sql = as_duckdb(&right, right.data_type.duckdb_name().as_str());
    if may_be_zero && zero != ZeroDivisor::Raises {
        guards.push((
            format!("{right_sql} = 0"),
            match zero {
                ZeroDivisor::Zero => "0".to_owned(),
                _ => "NULL".to_owned(),
            },
        ));
    }
    if let (Some(true), Some(bits)) = (left_type.signed(), left_type.bits())
        && dividend.0 == -(1i128 << (bits - 1))
        && divisor.0 <= -1
        && -1 <= divisor.1
    {
        let left_sql = as_duckdb(&left, left.data_type.duckdb_name().as_str());
        guards.push((
            format!("{left_sql} = {} AND {right_sql} = -1", dividend.0),
            match zero {
                ZeroDivisor::Raises => raise(DIVISION_ERROR, &result),
                _ => "0".to_owned(),
            },
        ));
    }
    let value = integer_result((&quotient, working), exact, (result, nullable), kind)?;
    if guards.is_empty() {
        return Ok(value);
    }
    let whens: Vec<String> = guards
        .iter()
        .map(|(test, then)| format!("WHEN {test} THEN {then}"))
        .collect();
    Ok(Emitted {
        bounds: None,
        sql: format!("CASE {} ELSE {} END", whens.join(" "), value.sql),
        ..value
    })
}

/// A comparison as ClickHouse's `UInt8`: numbers by their exact values, floats as IEEE 754 compares NaN, text bytewise, dates and times by instant.
pub(crate) fn comparison(
    (symbol, kind): (&str, &str),
    (left, right): (Emitted, Emitted),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if left.data_type == ClickHouseType::Nothing || right.data_type == ClickHouseType::Nothing {
        return Ok(nothing());
    }
    let (left_sql, right_sql) = comparable(kind, &left, &right)?;
    let _rule = site.log.rule(COMPARISON_RULE);
    if let (Some(x), Some(y)) = (integer_literal(&left), integer_literal(&right)) {
        let holds = match symbol {
            "=" => x == y,
            "<>" => x != y,
            "<" => x < y,
            "<=" => x <= y,
            ">" => x > y,
            _ => x >= y,
        };
        return Ok(predicate(holds.to_string(), false));
    }
    let mut test = format!("{left_sql} {symbol} {right_sql}");
    let nans: Vec<String> = [(&left, &left_sql), (&right, &right_sql)]
        .into_iter()
        .filter(|(value, _)| may_be_nan(value))
        .map(|(_, sql)| format!("isnan({sql})"))
        .collect();
    if !nans.is_empty() {
        test = match symbol {
            "<>" => format!("{test} OR {}", nans.join(" OR ")),
            _ => format!(
                "{test} AND NOT {}",
                match nans.len() {
                    1 => nans[0].clone(),
                    _ => format!("({})", nans.join(" OR ")),
                }
            ),
        };
        if left.nullable || right.nullable {
            test = format!(
                "CASE WHEN {left_sql} IS NULL OR {right_sql} IS NULL THEN NULL ELSE {test} END"
            );
        }
    }
    Ok(predicate(
        format!("({test})"),
        left.nullable || right.nullable,
    ))
}

/// The two operands as DuckDB compares them as ClickHouse does, or a refusal for types it compares otherwise.
pub(crate) fn comparable(
    kind: &str,
    left: &Emitted,
    right: &Emitted,
) -> Result<(String, String), Refusal> {
    let integral = |value: &Emitted| range_of(value).is_some();
    let exact_in_double = |value: &Emitted| {
        range_of(value)
            .is_some_and(|(low, high)| -EXACT_DOUBLE_INTEGER <= low && high <= EXACT_DOUBLE_INTEGER)
    };
    let decimal = |value: &Emitted| matches!(value.data_type, ClickHouseType::Decimal { .. });
    let dated = |value: &Emitted| {
        matches!(
            value.data_type,
            ClickHouseType::Date
                | ClickHouseType::Date32
                | ClickHouseType::DateTime
                | ClickHouseType::DateTime64 { .. }
        )
    };
    let zoned = left.data_type.is_zoned() || right.data_type.is_zoned();
    let timed = |value: &Emitted| {
        matches!(
            value.data_type.naive(),
            ClickHouseType::DateTime | ClickHouseType::DateTime64 { .. }
        )
    };
    let operand = |value: &Emitted| match &value.data_type {
        ClickHouseType::Float32 => format!("CAST({} AS DOUBLE)", value.sql),
        data_type if zoned && !data_type.is_zoned() => format!("timezone('UTC', {})", value.sql),
        _ => as_duckdb(value, value.data_type.duckdb_name().as_str()),
    };
    let both_bool =
        left.data_type == ClickHouseType::Bool && right.data_type == ClickHouseType::Bool;
    let as_number = |value: &Emitted| match value.data_type {
        ClickHouseType::Bool if !both_bool => format!("CAST({} AS UTINYINT)", value.sql),
        _ => operand(value),
    };
    let allowed = (integral(left) && integral(right))
        || (left.data_type.is_float() && (right.data_type.is_float() || exact_in_double(right)))
        || (right.data_type.is_float() && exact_in_double(left))
        || (decimal(left) && (decimal(right) || integral(right)))
        || (decimal(right) && integral(left))
        || (left.data_type == ClickHouseType::String && right.data_type == ClickHouseType::String)
        || (dated(left) && dated(right))
        || (zoned && timed(left) && timed(right));
    match allowed {
        true => Ok((as_number(left), as_number(right))),
        false => Err(outside(
            kind,
            format!(
                "no rule compares {} with {} as ClickHouse does",
                left.data_type.written(),
                right.data_type.written()
            ),
        )),
    }
}

/// `AND` or `OR` of any number of operands, three-valued as ClickHouse reads numbers.
pub(crate) fn logical(
    keyword: &str,
    values: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(LOGIC_RULE);
    let conditions = values
        .iter()
        .map(|value| condition(value, keyword))
        .collect::<Result<Vec<_>, _>>()?;
    let nullable = values.iter().any(|value| value.nullable);
    Ok(predicate(
        format!(
            "({})",
            conditions.join(&format!(" {} ", keyword.to_ascii_uppercase()))
        ),
        nullable,
    ))
}

/// `xor` of two or more operands: true when an odd number are true, NULL when any is.
pub(crate) fn xor(values: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    if values
        .iter()
        .any(|value| value.data_type == ClickHouseType::Nothing)
    {
        return Ok(nothing());
    }
    let _rule = site.log.rule(LOGIC_RULE);
    let mut conditions = values.iter().map(|value| condition(value, "xor"));
    let first = conditions
        .next()
        .ok_or_else(|| refused("function", "xor takes two operands or more".to_owned()))??;
    let mut folded = first;
    for next in conditions {
        folded = format!("({folded} <> {})", next?);
    }
    Ok(predicate(folded, values.iter().any(|value| value.nullable)))
}

/// `NOT value`.
pub(crate) fn not(value: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    if value.data_type == ClickHouseType::Nothing {
        return Ok(nothing());
    }
    let _rule = site.log.rule(LOGIC_RULE);
    let inner = condition(value, "not")?;
    Ok(predicate(
        match inner.as_str() {
            "true" => "false".to_owned(),
            "false" => "true".to_owned(),
            _ => format!("(NOT {inner})"),
        },
        value.nullable,
    ))
}

/// `value IS [NOT] NULL`, never NULL; a value of a type that is not `Nullable` folds.
pub(crate) fn null_test(value: &Emitted, negated: bool, site: Site<'_>) -> Emitted {
    let _rule = site.log.rule(NULL_RULE);
    let test = match (value.nullable, &value.data_type, negated) {
        (_, ClickHouseType::Nothing, false) => "true".to_owned(),
        (_, ClickHouseType::Nothing, true) | (false, _, false) => "false".to_owned(),
        (false, _, true) => "true".to_owned(),
        (true, _, false) => format!("({} IS NULL)", value.sql),
        (true, _, true) => format!("({} IS NOT NULL)", value.sql),
    };
    predicate(test, false)
}

/// `x [NOT] BETWEEN low AND high`, as ClickHouse reads it: two comparisons.
pub(crate) fn between(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let between = understood(payload, "between", &["this", "low", "high", "not"])?;
    let value = expression(field(between, "this"), site)?;
    let low = expression(field(between, "low"), site)?;
    let high = expression(field(between, "high"), site)?;
    let _rule = site.log.rule(MEMBERSHIP_RULE);
    let (first, second, keyword) = match flag(between, "not") {
        false => (">=", "<=", "and"),
        true => ("<", ">", "or"),
    };
    let lower = comparison((first, "between"), (value.clone(), low), site)?;
    let upper = comparison((second, "between"), (value, high), site)?;
    logical(keyword, &[lower, upper], site)
}

/// `x [NOT] IN (constants)`, each constant one the left operand's type holds exactly; ClickHouse converts the list to that type and never gives NULL for a NULL in it, so neither may appear. `GLOBAL` changes only how a distributed query sends the set to its shards, so on one server it is `IN`.
pub(crate) fn in_list(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let membership = understood(payload, "in", &["this", "expressions", "not", "global"])?;
    let value = expression(field(membership, "this"), site)?;
    let mut items: Vec<String> = Vec::new();
    for item in list(membership, "expressions") {
        let item = match node_kind(item) {
            Some(("paren", paren)) => field(understood(paren, "paren", &["this"])?, "this"),
            _ => item,
        };
        let constant = expression(item, site)?;
        let held = match (&constant.literal, value.data_type.range()) {
            (Some(Literal::Integer(number)), Some((low, high))) => {
                (low..=high).contains(number).then(|| number.to_string())
            }
            (Some(Literal::Text(_)), _) if value.data_type == ClickHouseType::String => {
                Some(constant.sql.clone())
            }
            _ => None,
        };
        let Some(held) = held else {
            return Err(outside(
                "in",
                format!(
                    "no rule converts this list item to {} as ClickHouse does",
                    value.data_type.written()
                ),
            ));
        };
        items.push(held);
    }
    if items.is_empty() {
        return Err(refused("in", "the list is empty".to_owned()));
    }
    let _rule = site.log.rule(MEMBERSHIP_RULE);
    let left = match value.data_type {
        ClickHouseType::Bool => format!("CAST({} AS UTINYINT)", value.sql),
        _ => value.sql.clone(),
    };
    let keyword = match flag(membership, "not") {
        true => "NOT IN",
        false => "IN",
    };
    Ok(predicate(
        format!("({left} {keyword} ({}))", items.join(", ")),
        value.nullable,
    ))
}

/// `CASE [x] WHEN ... THEN ... [ELSE ...] END`: ClickHouse's `multiIf`, or `caseWithExpression` comparing `x` with each `WHEN`, in the supertype of its values.
pub(crate) fn case(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let case = understood(payload, "case", &["operand", "whens", "else_"])?;
    let operand = match field(case, "operand") {
        Value::Null => None,
        operand => Some(expression(operand, site)?),
    };
    let mut branches: Vec<(Emitted, Emitted)> = Vec::new();
    for when in list(case, "whens") {
        let [test, value] = when.as_array().map_or(&[][..], Vec::as_slice) else {
            return Err(refused("case", "a WHEN has no THEN".to_owned()));
        };
        let test = expression(test, site)?;
        let test = match &operand {
            Some(operand) => comparison(("=", "case"), (operand.clone(), test), site)?,
            None => test,
        };
        branches.push((test, expression(value, site)?));
    }
    let otherwise = match field(case, "else_") {
        Value::Null => None,
        otherwise => Some(expression(otherwise, site)?),
    };
    conditional(&branches, otherwise, site, "case")
}

/// `multiIf`, `if` and `CASE`: the first branch whose test is true, else the default or NULL, in the supertype of the values. ClickHouse takes only a `UInt8`, `Bool` or NULL test, `Nullable` or not, and rejects any other before it reads a row.
pub(crate) fn conditional(
    branches: &[(Emitted, Emitted)],
    otherwise: Option<Emitted>,
    site: Site<'_>,
    kind: &str,
) -> Result<Emitted, Refusal> {
    if let Some((test, _)) = branches.iter().find(|(test, _)| {
        !matches!(
            test.data_type,
            ClickHouseType::Integer {
                signed: false,
                bits: 8
            } | ClickHouseType::Bool
                | ClickHouseType::Nothing
        )
    }) {
        let reason = format!(
            "ClickHouse rejects a {} condition here, which must be UInt8",
            test.data_type.written()
        );
        return Err(match kind {
            "case" => outside(kind, reason),
            _ => outside_function(kind, reason),
        });
    }
    let mut values: Vec<&Emitted> = branches.iter().map(|(_, value)| value).collect();
    if let Some(otherwise) = &otherwise {
        values.push(otherwise);
    }
    let types: Vec<&ClickHouseType> = values.iter().map(|value| &value.data_type).collect();
    let Some(result) = supertype(&types).or_else(|| {
        types
            .iter()
            .all(|data_type| **data_type == ClickHouseType::Nothing)
            .then_some(ClickHouseType::Nothing)
    }) else {
        return Err(outside(
            kind,
            format!(
                "ClickHouse finds no common type of {} here, or makes a Variant",
                types
                    .iter()
                    .map(|data_type| data_type.written())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    };
    let _rule = site.log.rule(CONDITIONAL_RULE);
    let as_result = |value: &Emitted| match value.data_type {
        ClickHouseType::Nothing => format!("CAST(NULL AS {})", result.duckdb_name()),
        _ => match integer_literal(value) {
            Some(number) => format!("CAST({number} AS {})", result.duckdb_name()),
            None => coerced(value, &result),
        },
    };
    let mut whens: Vec<String> = Vec::new();
    for (test, value) in branches {
        whens.push(format!(
            "WHEN {} THEN {}",
            condition(test, kind)?,
            as_result(value)
        ));
    }
    let otherwise_sql = match &otherwise {
        Some(otherwise) => format!(" ELSE {}", as_result(otherwise)),
        None => String::new(),
    };
    let nullable = otherwise.is_none() || values.iter().any(|value| value.nullable);
    if nullable && matches!(result, ClickHouseType::Tuple(_)) {
        return Err(outside(
            kind,
            "clickhouse.tuple: unproved NULL branch".to_owned(),
        ));
    }
    if nullable && matches!(result, ClickHouseType::Map(_)) {
        return Err(outside(
            kind,
            "clickhouse.map: unproved NULL branch".to_owned(),
        ));
    }
    if nullable && matches!(result, ClickHouseType::Array { .. }) {
        return Err(outside(
            kind,
            "clickhouse.array: a NULL branch needs a Variant result".to_owned(),
        ));
    }
    Ok(Emitted::typed(
        format!("CASE {}{otherwise_sql} END", whens.join(" ")),
        result,
        nullable,
    ))
}

/// `-x`: a constant folded in the smallest type holding it, as ClickHouse folds a negative literal; else `negate`.
pub(crate) fn negated(value: Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    match value.literal {
        Some(Literal::Integer(number)) if value.data_type.signed() == Some(false) => {
            return Ok(integer_constant(-number));
        }
        Some(Literal::Float(bits)) => return Ok(float_constant(-f64::from_bits(bits))),
        _ => {}
    }
    negate(value, site)
}

/// `negate(x)`: an unsigned integer into the next signed width, a signed one in its own type wrapping at its least value.
pub(crate) fn negate(value: Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    if value.data_type == ClickHouseType::Nothing {
        return Ok(nothing());
    }
    let _rule = site.log.rule(ARITHMETIC_RULE);
    if value.data_type.is_float() {
        return Ok(Emitted::typed(
            format!("(-{})", value.sql),
            value.data_type,
            value.nullable,
        ));
    }
    let result = match numeric(&value) {
        ClickHouseType::Integer {
            signed: false,
            bits,
        } => ClickHouseType::integer(true, (bits * 2).min(64)),
        ClickHouseType::Integer { signed: true, bits } if bits <= MAX_INTEGER_BITS => {
            ClickHouseType::integer(true, bits)
        }
        _ => {
            return Err(outside(
                "neg",
                format!("no rule negates {}", value.data_type.written()),
            ));
        }
    };
    let Some(range) = range_of(&value) else {
        return Err(outside("neg", "no rule bounds this integer".to_owned()));
    };
    let exact = (-range.1, -range.0);
    let working = holding_type((exact.0.min(range.0), exact.1.max(range.1))).unwrap_or("HUGEINT");
    integer_result(
        (&format!("-{}", as_duckdb(&value, working)), working),
        exact,
        (result, value.nullable),
        "neg",
    )
}
