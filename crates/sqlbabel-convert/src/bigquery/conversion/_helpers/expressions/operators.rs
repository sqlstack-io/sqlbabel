//! Operators: arithmetic and division raising where BigQuery raises, bitwise operators and shifts on INT64, comparisons treating NaN as BigQuery does, and logic.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{
    coerced, common_type, expression, including_geography, int_constant, is_null, supertype,
};
use crate::bigquery::conversion::_helpers::expressions::intervals::temporal_arithmetic;
use crate::bigquery::conversion::_helpers::expressions::literals::{
    boolean, bytes, float, int, numeric,
};
use crate::bigquery::conversion::_helpers::functions::structs::struct_compared;
use crate::bigquery::conversion::_helpers::support::guards::{
    conditions, finite_part, guarded, number_holds, part, quoted_text, typed,
};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, flag, list, node_kind, outside, refused, understood,
};
use crate::bigquery::conversion::constants::{
    ARITHMETIC_RULE, BITWISE_LENGTH_ERROR, BITWISE_RULE, COMPARISON_RULE, DIVISION_BY_ZERO_ERROR,
    DOUBLE_ONE, DOUBLE_ZERO, FLOAT_OVERFLOW_ERROR, INTEGER_OVERFLOW_ERROR, LEFT_SHIFT_KIND,
    LOGIC_RULE, MULTIPLY_KIND, SHIFT_ERROR, SHIFT_WIDTH,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// The largest INT64, the mask of every bit but the sign.
const LOW_BITS: i64 = i64::MAX;

/// The two operands of a binary node.
pub(crate) fn operands(
    payload: &Value,
    kind: &str,
    site: Site<'_>,
) -> Result<(Emitted, Emitted), Refusal> {
    let binary = understood(payload, kind, &["left", "right"])?;
    Ok((
        expression(field(binary, "left"), site)?,
        expression(field(binary, "right"), site)?,
    ))
}

/// A NULL of `data_type`.
pub(crate) fn null_of(data_type: BigqueryType) -> Emitted {
    Emitted {
        sql: format!("CAST(NULL AS {})", data_type.duckdb_name()),
        data_type,
        constant: Some(Constant::Null),
    }
}

/// `+`, `-` or `*`.
pub(crate) fn arithmetic(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (left, right) = operands(payload, kind, site)?;
    if let Some(result) = temporal_arithmetic(kind, &left, &right, site) {
        return result;
    }
    let _rule = site.log.rule(ARITHMETIC_RULE);
    arithmetic_of(kind, &left, &right, false)
}

/// `left <op> right` for `add`, `sub` or `mul`; with `safe`, NULL where BigQuery raises.
pub(crate) fn arithmetic_of(
    kind: &str,
    left: &Emitted,
    right: &Emitted,
    safe: bool,
) -> Result<Emitted, Refusal> {
    let data_type = match supertype(left.data_type, right.data_type) {
        Some(BigqueryType::Null) => BigqueryType::Int64,
        Some(data_type) if data_type.is_numeric() => data_type,
        _ => return Err(uncombined(kind, left, right)),
    };
    let symbol = match kind {
        "add" => "+",
        "sub" => "-",
        _ => "*",
    };
    if is_null(left) || is_null(right) {
        return Ok(null_of(data_type));
    }
    let (a, b) = match (kind, data_type) {
        ("mul", BigqueryType::Numeric) => (left.clone(), right.clone()),
        _ => (coerced(left, data_type), coerced(right, data_type)),
    };
    let plain = format!("({} {symbol} {})", a.sql, b.sql);
    match data_type {
        BigqueryType::Int64 => {
            if let (Some(x), Some(y)) = (int_constant(&a), int_constant(&b)) {
                let folded = match kind {
                    "add" => x.checked_add(y),
                    "sub" => x.checked_sub(y),
                    _ => x.checked_mul(y),
                };
                return Ok(
                    folded.map_or_else(|| overflowed(INTEGER_OVERFLOW_ERROR, data_type, safe), int)
                );
            }
            Ok(typed(tried(plain, safe), data_type))
        }
        BigqueryType::Numeric => {
            if kind == MULTIPLY_KIND
                && left.data_type == BigqueryType::Numeric
                && right.data_type == BigqueryType::Numeric
            {
                return Err(outside(
                    kind,
                    "NUMERIC times NUMERIC rounds its product to 9 digits, which no rule shows DuckDB doing alike"
                        .to_owned(),
                ));
            }
            Ok(typed(tried(plain, safe), data_type))
        }
        _ => {
            if let (Some(Constant::Float(x)), Some(Constant::Float(y))) = (&a.constant, &b.constant)
            {
                let result = match kind {
                    "add" => x + y,
                    "sub" => x - y,
                    _ => x * y,
                };
                return Ok(
                    match result.is_infinite() && x.is_finite() && y.is_finite() {
                        true => overflowed(FLOAT_OVERFLOW_ERROR, data_type, safe),
                        false => float(result),
                    },
                );
            }
            Ok(guarded(
                vec![(
                    conditions(vec![
                        Some(format!("isinf({plain})")),
                        finite_part(&a),
                        finite_part(&b),
                    ]),
                    FLOAT_OVERFLOW_ERROR,
                )],
                plain,
                data_type,
                safe,
            ))
        }
    }
}

/// `TRY(sql)` with `safe`, which gives NULL where DuckDB raises.
pub(crate) fn tried(sql: String, safe: bool) -> String {
    match safe {
        true => format!("TRY({sql})"),
        false => sql,
    }
}

/// A value raising `message` on every row, or NULL with `safe`.
fn overflowed(message: &str, data_type: BigqueryType, safe: bool) -> Emitted {
    guarded(
        vec![(Some(Vec::new()), message)],
        String::new(),
        data_type,
        safe,
    )
}

/// The refusal of two operands no BigQuery operator combines.
fn uncombined(kind: &str, left: &Emitted, right: &Emitted) -> Refusal {
    outside(
        kind,
        format!(
            "no rule applies {kind} to {} and {}",
            left.data_type.name(),
            right.data_type.name()
        ),
    )
}

/// Unary minus; with `safe`, NULL where BigQuery raises.
pub(crate) fn negated(operand: Emitted, site: Site<'_>, safe: bool) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(ARITHMETIC_RULE);
    match (&operand.constant, operand.data_type) {
        (Some(Constant::Null), BigqueryType::Null) => Ok(null_of(BigqueryType::Int64)),
        (Some(Constant::Null), data_type) => Ok(null_of(data_type)),
        (Some(Constant::Int(value)), _) => Ok(value.checked_neg().map_or_else(
            || overflowed(INTEGER_OVERFLOW_ERROR, BigqueryType::Int64, safe),
            int,
        )),
        (Some(Constant::Float(value)), _) => Ok(float(-value)),
        (Some(Constant::Numeric(text)), _) => Ok(numeric(match text.strip_prefix('-') {
            Some(positive) => positive.to_owned(),
            None => format!("-{text}"),
        })),
        (_, data_type) if data_type.is_numeric() => Ok(typed(
            tried(format!("(- {})", operand.sql), safe),
            data_type,
        )),
        (_, data_type) => Err(outside(
            "neg",
            format!("no rule negates {}", data_type.name()),
        )),
    }
}

/// `/`: FLOAT64 division raising on a zero divisor and on overflow, as BigQuery does.
pub(crate) fn division(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (left, right) = operands(payload, "div", site)?;
    if let Some(result) = temporal_arithmetic("div", &left, &right, site) {
        return result;
    }
    let _rule = site.log.rule(ARITHMETIC_RULE);
    division_of(&left, &right, false)
}

/// `left / right`; with `safe`, NULL where BigQuery raises.
pub(crate) fn division_of(left: &Emitted, right: &Emitted, safe: bool) -> Result<Emitted, Refusal> {
    match supertype(left.data_type, right.data_type) {
        Some(BigqueryType::Numeric) => {
            return Err(outside(
                "div",
                "NUMERIC division rounds its quotient to 9 digits, which no rule shows DuckDB doing alike"
                    .to_owned(),
            ));
        }
        Some(data_type) if data_type.is_numeric() || data_type == BigqueryType::Null => {}
        _ => return Err(uncombined("div", left, right)),
    }
    let data_type = BigqueryType::Float64;
    if is_null(left) || is_null(right) {
        return Ok(null_of(data_type));
    }
    let (a, b) = (coerced(left, data_type), coerced(right, data_type));
    if let (Some(Constant::Float(x)), Some(Constant::Float(y))) = (&a.constant, &b.constant) {
        let result = x / y;
        return Ok(
            match (
                *y == DOUBLE_ZERO,
                result.is_infinite() && x.is_finite() && y.is_finite(),
            ) {
                (true, _) => overflowed(DIVISION_BY_ZERO_ERROR, data_type, safe),
                (false, true) => overflowed(FLOAT_OVERFLOW_ERROR, data_type, safe),
                (false, false) => float(result),
            },
        );
    }
    let plain = format!("({} / {})", a.sql, b.sql);
    let shrinks = b
        .constant
        .as_ref()
        .is_some_and(|constant| number_holds(constant, |value| value.abs() >= DOUBLE_ONE));
    let mut checks = vec![(
        conditions(vec![
            part(
                &b,
                |constant| number_holds(constant, |value| value == DOUBLE_ZERO),
                format!("{} = 0", b.sql),
            ),
            part(&a, |_| true, format!("{} IS NOT NULL", a.sql)),
        ]),
        DIVISION_BY_ZERO_ERROR,
    )];
    if !shrinks {
        checks.push((
            conditions(vec![
                Some(format!("isinf({plain})")),
                finite_part(&a),
                finite_part(&b),
            ]),
            FLOAT_OVERFLOW_ERROR,
        ));
    }
    Ok(guarded(checks, plain, data_type, safe))
}

/// `&`, `|` and `^` of two INT64s; `^` is XOR, which DuckDB spells `xor`.
pub(crate) fn bitwise(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (left, right) = operands(payload, kind, site)?;
    let _rule = site.log.rule(BITWISE_RULE);
    if [&left, &right]
        .iter()
        .any(|value| value.data_type == BigqueryType::Bytes)
    {
        return bytes_bitwise(kind, &left, &right);
    }
    let (a, b) = integers(kind, &left, &right)?;
    if is_null(&a) || is_null(&b) {
        return Ok(null_of(BigqueryType::Int64));
    }
    if let (Some(x), Some(y)) = (int_constant(&a), int_constant(&b)) {
        return Ok(int(match kind {
            "bitwise_and" => x & y,
            "bitwise_or" => x | y,
            _ => x ^ y,
        }));
    }
    let sql = match kind {
        "bitwise_and" => format!("({} & {})", a.sql, b.sql),
        "bitwise_or" => format!("({} | {})", a.sql, b.sql),
        _ => format!("xor({}, {})", a.sql, b.sql),
    };
    Ok(typed(sql, BigqueryType::Int64))
}

/// The known bytes of a BYTES constant.
fn known_bytes(value: &Emitted) -> Option<&[u8]> {
    match &value.constant {
        Some(Constant::Bytes(read)) => Some(read),
        _ => None,
    }
}

/// `operation`, written over DuckDB BITs holding the bytes' bits, cast back to BYTES; DuckDB holds no empty BIT, so where every operand may be empty, empty operands give empty BYTES as in BigQuery.
fn over_bits(operation: String, operands: &[&Emitted]) -> Emitted {
    let result = format!("CAST({operation} AS BLOB)");
    if operands
        .iter()
        .any(|value| known_bytes(value).is_some_and(|read| !read.is_empty()))
    {
        return typed(result, BigqueryType::Bytes);
    }
    let lengths: Vec<String> = operands
        .iter()
        .map(|value| format!("octet_length({})", value.sql))
        .collect();
    typed(
        format!(
            "(CASE WHEN {} = 0 THEN {} ELSE {result} END)",
            lengths.join(" + "),
            operands[0].sql
        ),
        BigqueryType::Bytes,
    )
}

/// `&`, `|` and `^` of two BYTES of one length, byte by byte.
fn bytes_bitwise(kind: &str, left: &Emitted, right: &Emitted) -> Result<Emitted, Refusal> {
    let of_bytes =
        |value: &Emitted| matches!(value.data_type, BigqueryType::Bytes | BigqueryType::Null);
    if !(of_bytes(left) && of_bytes(right)) {
        return Err(uncombined(kind, left, right));
    }
    if is_null(left) || is_null(right) {
        return Ok(null_of(BigqueryType::Bytes));
    }
    if let (Some(x), Some(y)) = (known_bytes(left), known_bytes(right))
        && x.len() == y.len()
    {
        return Ok(bytes(
            x.iter()
                .zip(y)
                .map(|(a, b)| match kind {
                    "bitwise_and" => a & b,
                    "bitwise_or" => a | b,
                    _ => a ^ b,
                })
                .collect(),
        ));
    }
    let (a, b) = (
        format!("CAST({} AS BIT)", left.sql),
        format!("CAST({} AS BIT)", right.sql),
    );
    let operation = match kind {
        "bitwise_and" => format!("({a} & {b})"),
        "bitwise_or" => format!("({a} | {b})"),
        _ => format!("xor({a}, {b})"),
    };
    let unequal = match (known_bytes(left), known_bytes(right)) {
        (Some(_), Some(_)) => Vec::new(),
        _ => vec![format!(
            "octet_length({}) <> octet_length({})",
            left.sql, right.sql
        )],
    };
    Ok(guarded(
        vec![(Some(unequal), BITWISE_LENGTH_ERROR)],
        over_bits(operation, &[left, right]).sql,
        BigqueryType::Bytes,
        false,
    ))
}

/// The bits of BYTES `x` shifted by `count` as one string of bits, its length kept and zeros filling in; a negative count raises.
fn bytes_shift(leftward: bool, x: &Emitted, count: &Emitted) -> Result<Emitted, Refusal> {
    if !matches!(count.data_type, BigqueryType::Int64 | BigqueryType::Null) {
        return Err(uncombined("bitwise_left_shift", x, count));
    }
    if is_null(x) || is_null(count) {
        return Ok(null_of(BigqueryType::Bytes));
    }
    let symbol = if leftward { "<<" } else { ">>" };
    let bits = match int_constant(count) {
        Some(known) if (i64::from(i32::MIN)..=i64::from(i32::MAX)).contains(&known) => {
            count.sql.clone()
        }
        _ => format!("CAST(least({}, {}) AS INTEGER)", count.sql, i32::MAX),
    };
    let shifted = over_bits(format!("(CAST({} AS BIT) {symbol} {bits})", x.sql), &[x]);
    Ok(guarded(
        vec![(
            conditions(vec![part(
                count,
                |constant| matches!(constant, Constant::Int(value) if *value < 0),
                format!("{} < 0", count.sql),
            )]),
            SHIFT_ERROR,
        )],
        shifted.sql,
        BigqueryType::Bytes,
        false,
    ))
}

/// `BIT_COUNT` of BYTES: the set bits of every byte.
pub(crate) fn bytes_bit_count(x: &Emitted) -> Emitted {
    if let Some(read) = known_bytes(x) {
        return int(read.iter().map(|byte| i64::from(byte.count_ones())).sum());
    }
    typed(
        format!(
            "(CASE WHEN octet_length({0}) = 0 THEN 0 ELSE bit_count(CAST({0} AS BIT)) END)",
            x.sql
        ),
        BigqueryType::Int64,
    )
}

/// Both operands as INT64s; operands of another type are refused.
fn integers(kind: &str, left: &Emitted, right: &Emitted) -> Result<(Emitted, Emitted), Refusal> {
    let integral =
        |value: &Emitted| matches!(value.data_type, BigqueryType::Int64 | BigqueryType::Null);
    match integral(left) && integral(right) {
        true => Ok((
            coerced(left, BigqueryType::Int64),
            coerced(right, BigqueryType::Int64),
        )),
        false => Err(uncombined(kind, left, right)),
    }
}

/// `~x` of an INT64.
pub(crate) fn bitwise_not(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let operand = expression(
        field(understood(payload, "bitwise_not", &["this"])?, "this"),
        site,
    )?;
    let _rule = site.log.rule(BITWISE_RULE);
    match (&operand.constant, operand.data_type) {
        (Some(Constant::Null), _) => Ok(null_of(BigqueryType::Int64)),
        (Some(Constant::Int(value)), _) => Ok(int(!value)),
        (_, BigqueryType::Int64) => Ok(typed(format!("(~ {})", operand.sql), BigqueryType::Int64)),
        (Some(Constant::Bytes(read)), _) => Ok(bytes(read.iter().map(|byte| !byte).collect())),
        (_, BigqueryType::Bytes) => Ok(over_bits(
            format!("(~ CAST({} AS BIT))", operand.sql),
            &[&operand],
        )),
        (_, data_type) => Err(outside(
            "bitwise_not",
            format!("no rule inverts the bits of {}", data_type.name()),
        )),
    }
}

/// `<<` and `>>` of INT64s as BigQuery shifts: the bits of the 64-bit word, `>>` filling with zeros, a count of 64 or more giving 0 and a negative count raising.
pub(crate) fn shift(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (left, right) = operands(payload, kind, site)?;
    let _rule = site.log.rule(BITWISE_RULE);
    let leftward = kind == LEFT_SHIFT_KIND;
    if left.data_type == BigqueryType::Bytes {
        return bytes_shift(leftward, &left, &right);
    }
    let (x, n) = integers(kind, &left, &right)?;
    if is_null(&x) || is_null(&n) {
        return Ok(null_of(BigqueryType::Int64));
    }
    if let (Some(value), Some(count)) = (int_constant(&x), int_constant(&n)) {
        return Ok(match count {
            count if count < 0 => overflowed(SHIFT_ERROR, BigqueryType::Int64, false),
            count if count >= SHIFT_WIDTH => int(0),
            count => {
                let word = value as u64;
                int(match leftward {
                    true => (word << count) as i64,
                    false => (word >> count) as i64,
                })
            }
        });
    }
    let sql = &x.sql;
    if let Some(count) = int_constant(&n) {
        let shifted = match count {
            count if count < 0 => {
                return Ok(guarded(
                    vec![(
                        conditions(vec![part(&x, |_| true, format!("{sql} IS NOT NULL"))]),
                        SHIFT_ERROR,
                    )],
                    "NULL".to_owned(),
                    BigqueryType::Int64,
                    false,
                ));
            }
            count if count >= SHIFT_WIDTH => format!("({sql} & 0)"),
            0 => sql.clone(),
            count if leftward => {
                let kept = LOW_BITS >> count;
                format!(
                    "(CASE WHEN ({sql} & {sign}) = 0 THEN ({sql} & {kept}) << {count} ELSE (({sql} & {kept}) << {count}) | {minimum} END)",
                    sign = kept + 1,
                    minimum = int(i64::MIN).sql
                )
            }
            count => format!("(({sql} >> {count}) & {})", LOW_BITS >> (count - 1)),
        };
        return Ok(typed(shifted, BigqueryType::Int64));
    }
    let count = &n.sql;
    let negative = conditions(vec![
        Some(format!("{count} < 0")),
        part(&x, |_| true, format!("{sql} IS NOT NULL")),
    ])
    .unwrap_or_default()
    .join(" AND ");
    let shifted = match leftward {
        true => format!(
            "WHEN ({sql} >> (63 - {count})) & 1 = 0 THEN ({sql} & ({LOW_BITS} >> {count})) << {count} \
             ELSE (({sql} & ({LOW_BITS} >> {count})) << {count}) | {minimum}",
            minimum = int(i64::MIN).sql
        ),
        false => format!(
            "WHEN {count} = 0 THEN {sql} ELSE ({sql} >> {count}) & ({LOW_BITS} >> ({count} - 1))"
        ),
    };
    Ok(typed(
        format!(
            "(CASE WHEN {negative} THEN error({}) WHEN {count} >= {SHIFT_WIDTH} THEN {sql} & 0 {shifted} END)",
            quoted_text(SHIFT_ERROR)
        ),
        BigqueryType::Int64,
    ))
}

/// A comparison operator, `IS [NOT] DISTINCT FROM` included.
pub(crate) fn comparison(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (left, right) = operands(payload, kind, site)?;
    let _rule = site.log.rule(COMPARISON_RULE);
    compared(kind, &left, &right)
}

/// The SQL testing that two values are equal as BigQuery's `=` does.
pub(crate) fn equal_sql(left: &Emitted, right: &Emitted) -> Result<String, Refusal> {
    Ok(compared("eq", left, right)?.sql)
}

/// `left <kind> right`, a comparison of two values of one type or of two numbers; NaN equals nothing and orders before nothing, as in BigQuery.
pub(crate) fn compared(kind: &str, left: &Emitted, right: &Emitted) -> Result<Emitted, Refusal> {
    if matches!(left.data_type, BigqueryType::Struct(_))
        || matches!(right.data_type, BigqueryType::Struct(_))
    {
        return struct_compared(kind, left, right);
    }
    let data_type = match supertype(left.data_type, right.data_type) {
        Some(data_type) => data_type,
        None => return Err(uncombined(kind, left, right)),
    };
    if data_type == BigqueryType::Json {
        return Err(outside(kind, "BigQuery compares no JSON values".to_owned()));
    }
    if data_type == BigqueryType::Interval || data_type.range_element().is_some() {
        return Err(outside(
            kind,
            format!(
                "no rule compares {} values: DuckDB orders intervals with a month as 30 days and ranges as structs",
                data_type.name()
            ),
        ));
    }
    let (a, b) = (coerced(left, data_type), coerced(right, data_type));
    let symbol = match kind {
        "eq" => "=",
        "neq" => "<>",
        "lt" => "<",
        "lte" => "<=",
        "gt" => ">",
        "gte" => ">=",
        "null_safe_eq" => "IS NOT DISTINCT FROM",
        _ => "IS DISTINCT FROM",
    };
    let plain = format!("({} {symbol} {})", a.sql, b.sql);
    let mut unique: Vec<&Emitted> = vec![&a];
    if b.sql != a.sql {
        unique.push(&b);
    }
    let nans: Vec<&Emitted> = unique
        .iter()
        .copied()
        .filter(|value| may_be_nan(value))
        .collect();
    if nans.is_empty() || kind.starts_with("null_safe") {
        return Ok(typed(plain, BigqueryType::Bool));
    }
    let terms: Vec<String> = nans
        .iter()
        .map(|value| format!("isnan({})", value.sql))
        .collect();
    let mut condition = vec![match terms.len() {
        1 => terms[0].clone(),
        _ => format!("({})", terms.join(" OR ")),
    }];
    for value in &unique {
        let implied = nans.len() == 1 && nans[0].sql == value.sql;
        if value.constant.is_none() && !implied {
            condition.push(format!("{} IS NOT NULL", value.sql));
        }
    }
    let outcome = match kind {
        "neq" => "TRUE",
        _ => "FALSE",
    };
    Ok(typed(
        format!(
            "(CASE WHEN {} THEN {outcome} ELSE {plain} END)",
            condition.join(" AND ")
        ),
        BigqueryType::Bool,
    ))
}

/// Whether a value may be NaN: a FLOAT64 that is not a known number other than NaN.
pub(crate) fn may_be_nan(value: &Emitted) -> bool {
    value.data_type == BigqueryType::Float64
        && !matches!(value.constant, Some(Constant::Float(number)) if !number.is_nan())
        && value.constant != Some(Constant::Null)
}

/// `x [NOT] BETWEEN low AND high`.
pub(crate) fn between(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let between = understood(
        payload,
        "between",
        &["this", "low", "high", "not", "symmetric"],
    )?;
    if flag(between, "symmetric") {
        return Err(refused(
            "between",
            "no rule converts BETWEEN SYMMETRIC".to_owned(),
        ));
    }
    let value = expression(field(between, "this"), site)?;
    let low = expression(field(between, "low"), site)?;
    let high = expression(field(between, "high"), site)?;
    let _rule = site.log.rule(COMPARISON_RULE);
    let negation = |sql: String| match flag(between, "not") {
        true => format!("(NOT {sql})"),
        false => sql,
    };
    if [&value, &low, &high].into_iter().any(may_be_nan) {
        let above = compared("gte", &value, &low)?;
        let below = compared("lte", &value, &high)?;
        return Ok(typed(
            negation(format!("({} AND {})", above.sql, below.sql)),
            BigqueryType::Bool,
        ));
    }
    let Some(data_type) = common_type(&[value.clone(), low.clone(), high.clone()]) else {
        return Err(uncombined("between", &low, &high));
    };
    let [value, low, high] = [&value, &low, &high].map(|item| coerced(item, data_type));
    Ok(typed(
        negation(format!(
            "({} BETWEEN {} AND {})",
            value.sql, low.sql, high.sql
        )),
        BigqueryType::Bool,
    ))
}

/// `x [NOT] IN (a, b, ...)` of values.
pub(crate) fn in_list(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let membership = understood(payload, "in", &["this", "expressions", "not"])?;
    let value = expression(field(membership, "this"), site)?;
    let items: Vec<Emitted> = list(membership, "expressions")
        .iter()
        .map(|item| expression(item, site))
        .collect::<Result<_, _>>()?;
    let _rule = site.log.rule(COMPARISON_RULE);
    if items.is_empty() {
        return Err(refused("in", "the list is empty".to_owned()));
    }
    let negation = |sql: String| match flag(membership, "not") {
        true => format!("(NOT {sql})"),
        false => sql,
    };
    if may_be_nan(&value) || items.iter().any(may_be_nan) {
        let tests: Vec<String> = items
            .iter()
            .map(|item| equal_sql(&value, item))
            .collect::<Result<_, _>>()?;
        return Ok(typed(
            negation(format!("({})", tests.join(" OR "))),
            BigqueryType::Bool,
        ));
    }
    let mut all = items.clone();
    all.push(value.clone());
    let Some(data_type) = common_type(&all) else {
        return Err(refused(
            "in",
            "the value and the list have no common type".to_owned(),
        ));
    };
    let items: Vec<String> = items
        .iter()
        .map(|item| coerced(item, data_type).sql)
        .collect();
    Ok(typed(
        negation(format!(
            "({} IN ({}))",
            coerced(&value, data_type).sql,
            items.join(", ")
        )),
        BigqueryType::Bool,
    ))
}

/// A value read as a condition: a BOOL or a NULL.
fn condition(value: Emitted, kind: &str) -> Result<Emitted, Refusal> {
    match value.data_type {
        BigqueryType::Bool => Ok(value),
        BigqueryType::Null => Ok(null_of(BigqueryType::Bool)),
        data_type => Err(outside(
            kind,
            format!("{kind} reads a BOOL, not {}", data_type.name()),
        )),
    }
}

/// `AND` and `OR`.
pub(crate) fn logical(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (left, right) = operands(payload, kind, site)?;
    let _rule = site.log.rule(LOGIC_RULE);
    let (a, b) = (condition(left, kind)?, condition(right, kind)?);
    let symbol = match kind {
        "and" => "AND",
        _ => "OR",
    };
    Ok(typed(
        format!("({} {symbol} {})", a.sql, b.sql),
        BigqueryType::Bool,
    ))
}

/// `NOT x`.
pub(crate) fn not(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let operand = expression(field(understood(payload, "not", &["this"])?, "this"), site)?;
    let _rule = site.log.rule(LOGIC_RULE);
    let operand = condition(operand, "not")?;
    match operand.constant {
        Some(Constant::Bool(value)) => Ok(boolean(!value)),
        _ => Ok(typed(format!("(NOT {})", operand.sql), BigqueryType::Bool)),
    }
}

/// `x IS [NOT] NULL`, `x IS [NOT] TRUE` and `x IS [NOT] FALSE`.
pub(crate) fn truth_test(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let test = understood(payload, kind, &["this", "not"])?;
    let operand = including_geography(field(test, "this"), site)?;
    let _rule = site.log.rule(COMPARISON_RULE);
    let operand = match kind {
        "is_null" => operand,
        _ => condition(operand, kind)?,
    };
    let tested = match kind {
        "is_null" => "NULL",
        "is_true" => "TRUE",
        _ => "FALSE",
    };
    let not = match flag(test, "not") {
        true => "NOT ",
        false => "",
    };
    Ok(typed(
        format!("({} IS {not}{tested})", operand.sql),
        BigqueryType::Bool,
    ))
}

/// `x IS [NOT] UNKNOWN`, which tests a BOOL for NULL.
pub(crate) fn null_test(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let test = understood(payload, "is", &["left", "right"])?;
    let tested = match node_kind(field(test, "right")) {
        Some(("var", var)) => var.get("this").and_then(Value::as_str),
        _ => None,
    };
    let not = match tested.map(str::to_ascii_uppercase).as_deref() {
        Some("UNKNOWN") => "",
        Some("NOT UNKNOWN") => "NOT ",
        _ => return Err(refused("is", "no rule converts this IS test".to_owned())),
    };
    let operand = condition(expression(field(test, "left"), site)?, "is")?;
    let _rule = site.log.rule(COMPARISON_RULE);
    Ok(typed(
        format!("({} IS {not}NULL)", operand.sql),
        BigqueryType::Bool,
    ))
}
