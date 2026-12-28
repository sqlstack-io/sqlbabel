//! Number functions DuckDB computes exactly as ClickHouse: `abs`, `sign`, `sqrt`, `avg2`, `midpoint`, `min2`, `max2`, `greatest`, `least`, `clamp`, `positiveModulo`, `factorial`, `intExp2`, `intExp10`, the float tests and the constants.

use sqlbabel_blocks::steps::models::{ElementKind, ScalarOperand};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::literals::{
    float_constant, predicate, raise, typed_integer,
};
use crate::clickhouse::conversion::_helpers::expressions::operators::{
    as_double, integer_result, nothing,
};
use crate::clickhouse::conversion::_helpers::functions::bits::bit_call;
use crate::clickhouse::conversion::_helpers::functions::dates::date_call;
use crate::clickhouse::conversion::_helpers::functions::encoding::encoding_call;
use crate::clickhouse::conversion::_helpers::functions::rounding::rounding_call;
use crate::clickhouse::conversion::_helpers::support::integers::{
    as_duckdb, holding_type, integer_literal, range_of,
};
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{outside_function, quoted};
use crate::clickhouse::conversion::_helpers::support::typing::{coerced, supertype};
use crate::clickhouse::conversion::constants::{
    ARGUMENT_ERROR, DIVISION_ERROR, DIVISION_RULE, FACTORIAL_ONE_BELOW, MAX_FACTORIAL,
    MAX_INTEGER_BITS, NULL_RULE, NUMBER_FUNCTION_RULE,
};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted, Literal};

/// The arguments of a call `name` takes `count` of.
pub(crate) fn exactly<'a, const N: usize>(
    name: &str,
    arguments: &'a [Emitted],
) -> Result<&'a [Emitted; N], Refusal> {
    arguments
        .try_into()
        .map_err(|_| outside_function(name, "no rule takes these arguments".to_owned()))
}

/// Whether an integer, `Bool` aside, of at most 64 bits.
pub(crate) fn integral(value: &Emitted) -> bool {
    matches!(value.data_type, ClickHouseType::Integer { bits, .. } if bits <= 64)
}

/// Whether the value may be a float NaN, which ClickHouse compares as IEEE 754 does and DuckDB as the largest value.
pub(crate) fn may_be_nan(value: &Emitted) -> bool {
    value.data_type.is_float()
        && value.bounds.is_none()
        && !matches!(value.literal, Some(Literal::Float(bits)) if !f64::from_bits(bits).is_nan())
}

/// Whether `value` is a column of the input fixture, whose NULLs ClickHouse stores over a zero.
fn fixture_column(value: &Emitted, site: Site<'_>) -> bool {
    site.scope
        .columns
        .iter()
        .any(|column| quoted(&column.name) == value.sql)
}

/// A number function by name, `None` for a name no rule here converts.
pub(crate) fn number_call(
    name: &str,
    arguments: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let converted = match name {
        "identity" | "materialize" | "byteSize" | "defaultValueOfArgumentType" | "countDigits" => {
            let [value] = arguments else { return None };
            let ClickHouseType::Integer { bits, .. } = value.data_type else {
                return None;
            };
            if bits > MAX_INTEGER_BITS || !fixture_column(value, site) {
                return None;
            }
            let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
            Ok(match name {
                "identity" | "materialize" => value.clone(),
                "byteSize" => Emitted::typed(
                    format!("CAST({} AS UBIGINT)", bits / 8 + u8::from(value.nullable)),
                    ClickHouseType::integer(false, 64),
                    false,
                ),
                "defaultValueOfArgumentType" => {
                    let default = if value.nullable { "NULL" } else { "0" };
                    Emitted::typed(
                        format!("CAST({default} AS {})", value.data_type.duckdb_name()),
                        value.data_type.clone(),
                        value.nullable,
                    )
                }
                _ => Emitted::typed(
                    format!(
                        "CAST(length(ltrim(CAST({} AS VARCHAR), '-')) AS UTINYINT)",
                        value.sql
                    ),
                    ClickHouseType::integer(false, 8),
                    value.nullable,
                ),
            })
        }
        "abs" => abs(name, arguments, site),
        "toDecimalString" => decimal_string(name, arguments, site),
        "gcd" | "lcm" => common_factor(name, arguments, site),
        "widthBucket" | "width_bucket" => width_bucket(name, arguments, site),
        "sign" => sign(name, arguments, site),
        "sqrt" => sqrt(name, arguments, site),
        "e" | "pi" if arguments.is_empty() => {
            let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
            Ok(float_constant(match name {
                "e" => std::f64::consts::E,
                _ => std::f64::consts::PI,
            }))
        }
        "isNaN" | "isFinite" | "isInfinite" => float_test(name, arguments, site),
        "ifNotFinite" => if_not_finite(name, arguments, site),
        "avg2" => mean(name, arguments, site),
        "midpoint" if arguments.len() == 1 => {
            let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
            Ok(arguments[0].clone())
        }
        "midpoint" => mean(name, arguments, site),
        "min2" | "max2" => min_max_two(name, arguments, site),
        "greatest" | "least" => extreme(name, arguments, site),
        "clamp" => clamp(name, arguments, site),
        "pmod" | "positiveModulo" | "positive_modulo" => {
            positive_modulo(name, arguments, false, site)
        }
        "pmodOrNull" | "positiveModuloOrNull" | "positive_modulo_or_null" => {
            positive_modulo(name, arguments, true, site)
        }
        "factorial" => factorial(name, arguments, site),
        "intExp2" | "intExp10" => int_exp(name, arguments, site),
        "assumeNotNull" => assume_not_null(name, arguments, site),
        "divideOrNull" => divide_or_null(name, arguments, site),
        _ => {
            if matches!(arguments, [_] | [_, _]) && arguments.iter().all(integral) {
                let mut operands: Vec<(&str, ScalarOperand)> = Vec::with_capacity(arguments.len());
                for value in arguments {
                    let ClickHouseType::Integer { signed, bits } = value.data_type else {
                        return None;
                    };
                    operands.push((
                        &value.sql,
                        ScalarOperand {
                            kind: ElementKind::Integer { signed, bits },
                            nullable: value.nullable,
                        },
                    ));
                }
                if let Some((sql, nullable)) =
                    ScalarOperand::integer_math(name, &operands, site.log)
                {
                    return Some(Ok(Emitted::typed(sql, ClickHouseType::Float64, nullable)));
                }
            }
            return rounding_call(name, arguments, site)
                .or_else(|| bit_call(name, arguments, site))
                .or_else(|| encoding_call(name, arguments, site))
                .or_else(|| date_call(name, arguments, site));
        }
    };
    Some(converted)
}

/// `abs(x)`: a signed integer into the unsigned type of its width, which holds its least value's magnitude.
fn abs(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = exactly(name, arguments)?;
    let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
    match value.data_type {
        ClickHouseType::Nothing => Ok(nothing()),
        ClickHouseType::Integer { signed: false, .. } => Ok(value.clone()),
        ClickHouseType::Integer { signed: true, bits } if bits <= MAX_INTEGER_BITS => {
            let range = range_of(value).unwrap_or_default();
            let magnitude = range.0.abs().max(range.1.abs());
            let working = holding_type((-magnitude, magnitude)).unwrap_or("HUGEINT");
            integer_result(
                (&format!("abs({})", as_duckdb(value, working)), working),
                (
                    match range.0 <= 0 && 0 <= range.1 {
                        true => 0,
                        false => range.0.abs().min(range.1.abs()),
                    },
                    magnitude,
                ),
                (ClickHouseType::integer(false, bits), value.nullable),
                name,
            )
        }
        ClickHouseType::Float32 | ClickHouseType::Float64 | ClickHouseType::Decimal { .. } => {
            Ok(Emitted::typed(
                format!("abs({})", value.sql),
                value.data_type.clone(),
                value.nullable,
            ))
        }
        ref data_type => Err(outside_function(
            name,
            format!("no rule takes abs of {}", data_type.written()),
        )),
    }
}

/// `sign(x)`: -1, 0 or 1 as an `Int8`; ClickHouse gives a NaN 1.
fn sign(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = exactly(name, arguments)?;
    if !(value.data_type.is_number()) || may_be_nan(value) {
        return Err(outside_function(
            name,
            format!("no rule takes sign of {} here", value.data_type.written()),
        ));
    }
    let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
    Ok(Emitted {
        bounds: Some((-1, 1)),
        ..Emitted::typed(
            format!("CAST(sign({}) AS TINYINT)", value.sql),
            ClickHouseType::integer(true, 8),
            value.nullable,
        )
    })
}

/// `sqrt(x)`: a `Float64`, correctly rounded in both engines as IEEE 754 requires, NaN below zero.
fn sqrt(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = exactly(name, arguments)?;
    let exact_double = |value: &Emitted| {
        range_of(value).is_some_and(|(low, high)| -(1i128 << 53) <= low && high <= 1i128 << 53)
    };
    if !(value.data_type.is_float() || exact_double(value)) {
        return Err(outside_function(
            name,
            format!("no rule takes sqrt of {} here", value.data_type.written()),
        ));
    }
    let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
    Ok(Emitted::typed(
        format!("sqrt({})", as_double(value)),
        ClickHouseType::Float64,
        value.nullable,
    ))
}

/// `isNaN`, `isFinite` and `isInfinite`, of any number; an integer is always finite.
fn float_test(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = exactly(name, arguments)?;
    if !(value.data_type.is_number() || value.data_type == ClickHouseType::Bool) {
        return Err(outside_function(
            name,
            format!("no rule tests {}", value.data_type.written()),
        ));
    }
    let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
    let function = match name {
        "isNaN" => "isnan",
        "isFinite" => "isfinite",
        _ => "isinf",
    };
    let test = match value.data_type.is_float() {
        true => format!("{function}({})", value.sql),
        false => {
            let constant = matches!(name, "isFinite").to_string();
            match value.nullable {
                true => format!("CASE WHEN {} IS NOT NULL THEN {constant} END", value.sql),
                false => constant,
            }
        }
    };
    Ok(predicate(test, value.nullable))
}

/// `ifNotFinite(x, y)`: `x` when it is finite, else `y`, in their supertype; a NULL `x` gives `y`.
fn if_not_finite(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value, otherwise] = exactly(name, arguments)?;
    let result = supertype(&[&value.data_type, &otherwise.data_type])
        .filter(|result| result.is_float() && value.data_type.is_float())
        .ok_or_else(|| outside_function(name, "no rule takes these arguments".to_owned()))?;
    let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
    Ok(Emitted::typed(
        format!(
            "CASE WHEN isfinite({}) THEN {} ELSE {} END",
            value.sql,
            coerced(value, &result),
            coerced(otherwise, &result)
        ),
        result,
        otherwise.nullable,
    ))
}

/// `avg2(x, y)` and `midpoint(x, ...)`: the mean of the values not NULL, integers truncated toward zero in their supertype, floats as `(x + y) / 2`.
fn mean(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let mean = plain_mean(name, arguments, site)?;
    match arguments {
        [left, right] if left.nullable || right.nullable => {
            let as_result = |value: &Emitted| match integer_literal(value) {
                Some(number) => format!("CAST({number} AS {})", mean.data_type.duckdb_name()),
                None => coerced(value, &mean.data_type),
            };
            let mut whens: Vec<String> = Vec::new();
            if left.nullable {
                whens.push(format!(
                    "WHEN {} IS NULL THEN {}",
                    left.sql,
                    as_result(right)
                ));
            }
            if right.nullable {
                whens.push(format!(
                    "WHEN {} IS NULL THEN {}",
                    right.sql,
                    as_result(left)
                ));
            }
            Ok(Emitted {
                sql: format!("CASE {} ELSE {} END", whens.join(" "), mean.sql),
                bounds: None,
                nullable: left.nullable && right.nullable,
                ..mean
            })
        }
        [_, _, _, ..] if arguments.iter().any(|value| value.nullable) => Err(outside_function(
            name,
            "no rule takes the mean of more than two values that may be NULL".to_owned(),
        )),
        _ => Ok(mean),
    }
}

/// The mean of `arguments` none of which is NULL.
fn plain_mean(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let wrong = || outside_function(name, "no rule takes these arguments".to_owned());
    match (name, arguments.len()) {
        ("avg2", 2) => {}
        ("midpoint", 1..) => {}
        _ => return Err(wrong()),
    }
    if arguments
        .iter()
        .all(|value| value.data_type == ClickHouseType::Nothing)
    {
        return Ok(nothing());
    }
    if arguments
        .iter()
        .any(|value| value.data_type == ClickHouseType::Nothing)
    {
        return Err(wrong());
    }
    let nullable = arguments.iter().any(|value| value.nullable);
    if let [value] = arguments {
        if !(value.data_type.is_number()) {
            return Err(wrong());
        }
        let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
        return Ok(value.clone());
    }
    let count = arguments.len() as i128;
    if arguments.iter().any(|value| value.data_type.is_float()) {
        if !arguments
            .iter()
            .all(|value| value.data_type.is_float() || integral(value))
        {
            return Err(wrong());
        }
        let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
        let terms: Vec<String> = arguments.iter().map(as_double).collect();
        return Ok(Emitted::typed(
            format!("(({}) / {count})", terms.join(" + ")),
            ClickHouseType::Float64,
            nullable,
        ));
    }
    let types: Vec<&ClickHouseType> = arguments.iter().map(|value| &value.data_type).collect();
    let result = supertype(&types)
        .filter(|result| result.bits().is_some())
        .ok_or_else(wrong)?;
    let ranges = arguments
        .iter()
        .map(range_of)
        .collect::<Option<Vec<_>>>()
        .ok_or_else(wrong)?;
    let sum = ranges
        .iter()
        .fold((0i128, 0i128), |(low, high), (least, most)| {
            (low + least, high + most)
        });
    let working = holding_type(sum).unwrap_or("HUGEINT");
    let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
    let terms: Vec<String> = arguments
        .iter()
        .enumerate()
        .map(|(index, value)| match index {
            0 => as_duckdb(value, working),
            _ => as_duckdb(value, value.data_type.duckdb_name().as_str()),
        })
        .collect();
    let (low, high) = result.range().ok_or_else(wrong)?;
    integer_result(
        (&format!("({}) // {count}", terms.join(" + ")), working),
        (
            (sum.0 / count).max(low).min(high),
            (sum.1 / count).max(low).min(high),
        ),
        (result, nullable),
        name,
    )
}

/// `min2(x, y)` and `max2(x, y)`: a `Float64`, `y` unless `x` compares less or greater as IEEE 754 compares.
fn min_max_two(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [left, right] = exactly(name, arguments)?;
    if [left, right]
        .iter()
        .any(|value| !(value.data_type.is_float() || integral(value)))
    {
        return Err(outside_function(
            name,
            "no rule takes these arguments".to_owned(),
        ));
    }
    let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
    let (symbol, function) = match name {
        "max2" => (">", "greatest"),
        _ => ("<", "least"),
    };
    let (x, y) = (as_double(left), as_double(right));
    let sql = match (
        may_be_nan(left) || may_be_nan(right),
        left.nullable || right.nullable,
    ) {
        (false, false) => format!("{function}({x}, {y})"),
        (false, true) => {
            format!("CASE WHEN {x} IS NOT NULL AND {y} IS NOT NULL THEN {function}({x}, {y}) END")
        }
        (true, _) => {
            let nan = match symbol {
                ">" => format!("NOT isnan({x})"),
                _ => format!("NOT isnan({y})"),
            };
            format!(
                "CASE WHEN {x} IS NULL THEN NULL WHEN {x} {symbol} {y} AND {nan} THEN {x} ELSE {y} END"
            )
        }
    };
    Ok(Emitted::typed(
        sql,
        ClickHouseType::Float64,
        left.nullable || right.nullable,
    ))
}

/// `greatest(...)` and `least(...)`: the extreme value in the supertype, NULLs skipped as DuckDB skips them; NaN, which they compare otherwise, refused.
fn extreme(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let present: Vec<&Emitted> = arguments
        .iter()
        .filter(|value| value.data_type != ClickHouseType::Nothing)
        .collect();
    let types: Vec<&ClickHouseType> = present.iter().map(|value| &value.data_type).collect();
    let Some(result) = supertype(&types).filter(|result| {
        result.is_number() || matches!(result, ClickHouseType::String | ClickHouseType::Bool)
    }) else {
        return match present.is_empty() && !arguments.is_empty() {
            true => Ok(nothing()),
            false => Err(outside_function(
                name,
                "no rule takes these arguments".to_owned(),
            )),
        };
    };
    if present.iter().any(|value| may_be_nan(value)) {
        return Err(outside_function(
            name,
            "no rule orders a NaN as ClickHouse does here".to_owned(),
        ));
    }
    let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
    let nullable = present.iter().all(|value| value.nullable) || present.len() < arguments.len();
    let sql = match present.as_slice() {
        [only] => coerced(only, &result),
        values => format!(
            "{name}({})",
            values
                .iter()
                .map(|value| coerced(value, &result))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };
    Ok(Emitted::typed(sql, result, nullable))
}

/// `clamp(x, low, high)`: `x` held between the bounds in their supertype, NULL when any is; bounds out of order raise.
fn clamp(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value, low, high] = exactly(name, arguments)?;
    if [value, low, high]
        .iter()
        .any(|argument| argument.data_type == ClickHouseType::Nothing)
    {
        return Ok(nothing());
    }
    let result = supertype(&[&value.data_type, &low.data_type, &high.data_type])
        .filter(|result| result.is_number() || *result == ClickHouseType::String)
        .ok_or_else(|| outside_function(name, "no rule takes these arguments".to_owned()))?;
    if [value, low, high]
        .iter()
        .any(|argument| may_be_nan(argument))
    {
        return Err(outside_function(
            name,
            "no rule clamps a NaN as ClickHouse does".to_owned(),
        ));
    }
    let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
    let (x, lo, hi) = (
        coerced(value, &result),
        coerced(low, &result),
        coerced(high, &result),
    );
    let nullable = value.nullable || low.nullable || high.nullable;
    let ordered = match (integer_literal(low), integer_literal(high)) {
        (Some(least), Some(most)) => least <= most,
        _ => false,
    };
    let clamped = format!("least(greatest({x}, {lo}), {hi})");
    let mut whens: Vec<String> = Vec::new();
    if nullable {
        let tests: Vec<String> = [(value, &x), (low, &lo), (high, &hi)]
            .into_iter()
            .filter(|(argument, _)| argument.nullable)
            .map(|(_, sql)| format!("{sql} IS NULL"))
            .collect();
        whens.push(format!("WHEN {} THEN NULL", tests.join(" OR ")));
    }
    if !ordered {
        whens.push(format!(
            "WHEN {lo} > {hi} THEN {}",
            raise(ARGUMENT_ERROR, &result)
        ));
    }
    let sql = match whens.is_empty() {
        true => clamped,
        false => format!("CASE {} ELSE {clamped} END", whens.join(" ")),
    };
    Ok(Emitted::typed(sql, result, nullable))
}

/// Integer text with a constant number of trailing fractional zeros, without decimal rounding.
fn decimal_string(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value, scale] = exactly(name, arguments)?;
    let Some(digits @ 0..=77) =
        integer_literal(scale).filter(|_| integral(value) && !scale.nullable)
    else {
        return Err(outside_function(
            name,
            "no rule formats this value and scale".to_owned(),
        ));
    };
    let text = format!("CAST({} AS VARCHAR)", value.sql);
    let sql = match digits {
        0 => text,
        _ => format!("({text} || '.' || repeat('0', {digits}))"),
    };
    let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
    Ok(Emitted::typed(sql, ClickHouseType::String, value.nullable))
}

/// Bound products to signed 64 bits and differences to integers exactly represented by a double.
fn fits_i32(value: &Emitted) -> bool {
    integral(value)
        && range_of(value)
            .is_some_and(|(lo, hi)| lo >= i128::from(i32::MIN) && hi <= i128::from(i32::MAX))
}

/// ClickHouse divides before scaling, so 29 in 100 buckets spanning 0 to 100 lands in bucket 29.
fn width_bucket(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value, low, high, count] = exactly(name, arguments)?;
    if !arguments.iter().all(fits_i32)
        || value.data_type != low.data_type
        || value.data_type != high.data_type
        || count.data_type != ClickHouseType::integer(false, 32)
        || (count.nullable && !fixture_column(count, site))
    {
        return Err(outside_function(
            name,
            "no rule takes these bucket arguments".to_owned(),
        ));
    }
    let [x, a, b] = [value, low, high].map(|v| as_duckdb(v, "BIGINT"));
    let n = as_duckdb(count, "BIGINT");
    let result = ClickHouseType::integer(false, 64);
    let error = raise(ARGUMENT_ERROR, &result);
    let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
    Ok(Emitted::typed(
        format!(
            "CAST(CASE WHEN coalesce({n}, 0) = 0 THEN {error} WHEN {x} IS NULL OR {a} IS NULL OR {b} IS NULL THEN NULL WHEN {a} >= {b} OR {x} < {a} THEN 0 WHEN {x} >= {b} THEN {n} + 1 ELSE floor(({x} - {a}) / ({b} - {a}) * {n}) + 1 END AS UBIGINT)"
        ),
        result,
        arguments.iter().any(|arg| arg.nullable),
    ))
}

/// Both divisor orders must be valid before ClickHouse widens the operands, including zeros under fixture NULLs.
fn common_factor(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [left, right] = exactly(name, arguments)?;
    let unsupported = || outside_function(name, "no rule takes these integer operands".to_owned());
    let ClickHouseType::Integer { signed, bits } = left.data_type else {
        return Err(unsupported());
    };
    if right.data_type != left.data_type
        || !arguments.iter().all(fits_i32)
        || arguments
            .iter()
            .any(|arg| arg.nullable && !fixture_column(arg, site))
    {
        return Err(unsupported());
    }
    let result = ClickHouseType::integer(signed, (bits * 2).min(MAX_INTEGER_BITS));
    let min = -(1i128 << (bits - 1));
    let x = as_duckdb(left, "BIGINT");
    let y = as_duckdb(right, "BIGINT");
    let error = raise(DIVISION_ERROR, &result);
    let _rule = site.log.rule(DIVISION_RULE);
    Ok(Emitted::typed(
        format!(
            "CASE WHEN coalesce({x}, 0) = 0 OR coalesce({y}, 0) = 0 OR ({x} = {min} AND {y} = -1) OR ({y} = {min} AND {x} = -1) THEN {error} ELSE CAST({name}({x}, {y}) AS {}) END",
            result.duckdb_name()
        ),
        result,
        left.nullable || right.nullable,
    ))
}

/// `positiveModulo(x, y)` of signed integers: the remainder plus `|y|` when negative, in the unsigned type of `y`'s width; a zero `y` raises, or gives NULL in the `OrNull` form.
fn positive_modulo(
    name: &str,
    arguments: &[Emitted],
    or_null: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [left, right] = exactly(name, arguments)?;
    if left.data_type == ClickHouseType::Nothing || right.data_type == ClickHouseType::Nothing {
        return Ok(nothing());
    }
    if (left.data_type.is_float() || right.data_type.is_float())
        && [left, right]
            .iter()
            .all(|value| value.data_type.is_float() || integral(value))
    {
        return Ok(float_positive_modulo(left, right, or_null, site));
    }
    let (
        &ClickHouseType::Integer {
            signed: left_signed,
            bits: left_bits,
        },
        &ClickHouseType::Integer {
            signed: right_signed,
            bits: right_bits,
        },
    ) = (&left.data_type, &right.data_type)
    else {
        return Err(outside_function(
            name,
            "no rule takes the positive remainder of these types".to_owned(),
        ));
    };
    if left_signed != right_signed || left_bits > MAX_INTEGER_BITS || right_bits > MAX_INTEGER_BITS
    {
        return Err(outside_function(
            name,
            "no rule takes the positive remainder of these types".to_owned(),
        ));
    }
    let result = ClickHouseType::integer(false, right_bits);
    let _rule = site
        .log
        .rule(crate::clickhouse::conversion::constants::DIVISION_RULE);
    let (x, y) = (
        as_duckdb(left, "HUGEINT"),
        as_duckdb(right, right.data_type.duckdb_name().as_str()),
    );
    let nullable = left.nullable || right.nullable || or_null;
    if !left_signed {
        let mut sql = format!("CAST({x} % {y} AS {})", result.duckdb_name());
        if or_null {
            sql = format!("CASE WHEN {y} <> 0 THEN {sql} END");
        }
        return Ok(Emitted::typed(sql, result, nullable));
    }
    let left_min = -(1i128 << (left_bits - 1));
    let right_min = -(1i128 << (right_bits - 1));
    let mut whens: Vec<String> = vec![match or_null {
        true => format!("WHEN {y} = 0 THEN NULL"),
        false => format!("WHEN {y} = 0 THEN {}", raise(DIVISION_ERROR, &result)),
    }];
    match or_null {
        true => whens.push(format!("WHEN {y} = -1 THEN 0")),
        false => whens.push(format!(
            "WHEN {y} = -1 AND {x} = {left_min} THEN {}",
            raise(DIVISION_ERROR, &result)
        )),
    }
    whens.push(format!(
        "WHEN {y} = {right_min} AND {x} % {y} < 0 THEN {}",
        raise(DIVISION_ERROR, &result)
    ));
    let remainder = format!("{x} % {y}");
    let sql = format!(
        "CASE {} WHEN {remainder} < 0 THEN CAST({remainder} + abs(CAST({y} AS HUGEINT)) AS {duck}) ELSE CAST({remainder} AS {duck}) END",
        whens.join(" "),
        duck = result.duckdb_name()
    );
    Ok(Emitted::typed(sql, result, nullable))
}

/// `positiveModulo(x, y)` with a float: ClickHouse's `x - trunc(x / y) * y` in `Float64`, plus `|y|` when negative; the `OrNull` form gives NULL for a zero `y`.
fn float_positive_modulo(
    left: &Emitted,
    right: &Emitted,
    or_null: bool,
    site: Site<'_>,
) -> Emitted {
    let _rule = site
        .log
        .rule(crate::clickhouse::conversion::constants::DIVISION_RULE);
    let (x, y) = (as_double(left), as_double(right));
    let remainder = format!("({x} - trunc({x} / {y}) * {y})");
    let zero = match or_null {
        true => format!("WHEN {y} = 0 THEN NULL "),
        false => String::new(),
    };
    Emitted::typed(
        format!("CASE {zero}WHEN {remainder} < 0 THEN {remainder} + abs({y}) ELSE {remainder} END"),
        ClickHouseType::Float64,
        left.nullable || right.nullable || or_null,
    )
}

/// `factorial(n)`: a `UInt64`, 1 for any `n` below 2; past 20 it raises, for a constant when ClickHouse analyses the query, rows or none.
fn factorial(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = exactly(name, arguments)?;
    if !integral(value) {
        return Err(outside_function(
            name,
            "no rule takes the factorial of this type".to_owned(),
        ));
    }
    let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
    let result = ClickHouseType::integer(false, 64);
    if let Some(number) = integer_literal(value) {
        if number > MAX_FACTORIAL {
            site.scope.reject(ARGUMENT_ERROR);
            return Ok(Emitted::typed(
                raise(ARGUMENT_ERROR, &result),
                result,
                false,
            ));
        }
        let product: i128 = (FACTORIAL_ONE_BELOW..=number).product();
        return Ok(typed_integer(product, result));
    }
    let x = as_duckdb(value, value.data_type.duckdb_name().as_str());
    let (low, high) = range_of(value)
        .ok_or_else(|| outside_function(name, "no rule bounds this integer".to_owned()))?;
    let mut whens: Vec<String> = Vec::new();
    if high > MAX_FACTORIAL {
        whens.push(format!(
            "WHEN {x} > {MAX_FACTORIAL} THEN {}",
            raise(ARGUMENT_ERROR, &result)
        ));
    }
    if low < FACTORIAL_ONE_BELOW {
        whens.push(format!(
            "WHEN {x} < {FACTORIAL_ONE_BELOW} THEN CAST(1 AS UBIGINT)"
        ));
    }
    let product = format!("CAST(factorial(CAST({x} AS INTEGER)) AS UBIGINT)");
    let sql = match (
        whens.is_empty(),
        high < FACTORIAL_ONE_BELOW && !value.nullable,
    ) {
        (_, true) => "CAST(1 AS UBIGINT)".to_owned(),
        (true, false) => product,
        (false, false) => format!("CASE {} ELSE {product} END", whens.join(" ")),
    };
    Ok(Emitted::typed(sql, result, value.nullable))
}

/// `intExp2(n)` and `intExp10(n)`: a `UInt64`, 0 below 0 and the type's largest value once the power leaves it.
fn int_exp(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = exactly(name, arguments)?;
    if !integral(value) {
        return Err(outside_function(
            name,
            "no rule takes a power of this type".to_owned(),
        ));
    }
    let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
    let (base, largest) = match name {
        "intExp2" => (2, 63),
        _ => (10, 19),
    };
    let x = as_duckdb(value, value.data_type.duckdb_name().as_str());
    Ok(Emitted::typed(
        format!(
            "CASE WHEN {x} < 0 THEN CAST(0 AS UBIGINT) WHEN {x} > {largest} THEN CAST({} AS UBIGINT) ELSE CAST(pow(CAST({base} AS UHUGEINT), CAST({x} AS INTEGER)) AS UBIGINT) END",
            u64::MAX
        ),
        ClickHouseType::integer(false, 64),
        value.nullable,
    ))
}

/// `assumeNotNull(x)` of an input column: its value, or the zero ClickHouse stores under a NULL.
fn assume_not_null(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = exactly(name, arguments)?;
    if !value.nullable {
        let _rule = site.log.rule(NULL_RULE);
        return Ok(value.clone());
    }
    let zero = match &value.data_type {
        ClickHouseType::String => "''".to_owned(),
        data_type if data_type.is_number() => format!("CAST(0 AS {})", data_type.duckdb_name()),
        _ => String::new(),
    };
    if zero.is_empty() || !fixture_column(value, site) {
        return Err(outside_function(
            name,
            "no rule knows the value ClickHouse stores under this NULL".to_owned(),
        ));
    }
    let _rule = site.log.rule(NULL_RULE);
    Ok(Emitted::typed(
        format!("coalesce({}, {zero})", value.sql),
        value.data_type.clone(),
        false,
    ))
}

/// `divideOrNull(x, y)`: `x / y` as a `Float64`, NULL for a zero divisor.
fn divide_or_null(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [left, right] = exactly(name, arguments)?;
    if [left, right]
        .iter()
        .any(|value| !(value.data_type.is_float() || integral(value)))
    {
        return Err(outside_function(
            name,
            "no rule takes these arguments".to_owned(),
        ));
    }
    let _rule = site
        .log
        .rule(crate::clickhouse::conversion::constants::DIVISION_RULE);
    let (x, y) = (as_double(left), as_double(right));
    Ok(Emitted::typed(
        format!("CASE WHEN {y} <> 0 THEN {x} / {y} END"),
        ClickHouseType::Float64,
        true,
    ))
}
