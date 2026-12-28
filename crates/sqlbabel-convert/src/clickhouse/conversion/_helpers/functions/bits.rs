//! Bit functions at the width of their operand types: `bitAnd`, `bitOr`, `bitXor`, `bitNot`, the shifts, `bitTest` and its kin, `bitCount` and `bitHammingDistance`.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::literals::{predicate, raise};
use crate::clickhouse::conversion::_helpers::expressions::operators::{integer_result, nothing};
use crate::clickhouse::conversion::_helpers::functions::numbers::{exactly, integral};
use crate::clickhouse::conversion::_helpers::support::integers::{
    as_duckdb, holding_type, integer_literal, narrowed, range_of, wrapped_constant,
};
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::outside_function;
use crate::clickhouse::conversion::constants::{ARGUMENT_ERROR, BIT_RULE};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted};

/// A bit function by name, `None` for a name no rule here converts.
pub(crate) fn bit_call(
    name: &str,
    arguments: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    if arguments
        .iter()
        .any(|argument| argument.data_type == ClickHouseType::Nothing)
        && matches!(
            (name, arguments),
            ("bitNot" | "bitCount", [_])
                | ("bitTestAll" | "bitTestAny", [_, ..])
                | (
                    "bitAnd"
                        | "bitOr"
                        | "bitXor"
                        | "bitShiftLeft"
                        | "bitShiftRight"
                        | "bitRotateLeft"
                        | "bitRotateRight"
                        | "bitTest"
                        | "bitHammingDistance",
                    [_, _]
                )
        )
    {
        return Some(Ok(nothing()));
    }
    let converted = match name {
        "bitAnd" | "bitOr" | "bitXor" => logical(name, arguments, site),
        "byteSwap" => byte_swap(name, arguments, site),
        "bitNot" => bit_not(name, arguments, site),
        "bitShiftLeft" => shift_left(name, arguments, site),
        "bitShiftRight" => shift_right(name, arguments, site),
        "bitRotateLeft" | "bitRotateRight" => rotate(name, arguments, site),
        "bitTest" | "bitTestAll" | "bitTestAny" => test(name, arguments, site),
        "bitCount" => bit_count(name, arguments, site),
        "bitHammingDistance" => hamming(name, arguments, site),
        _ => reinterpret(name, reinterpreted_type(name)?, arguments, site),
    };
    Some(converted)
}

/// The integers of a call, refused unless each is an integer of at most 64 bits.
fn integers<'a, const N: usize>(
    name: &str,
    arguments: &'a [Emitted],
) -> Result<&'a [Emitted; N], Refusal> {
    let values = exactly::<N>(name, arguments)?;
    match values.iter().all(integral) {
        true => Ok(values),
        false => Err(outside_function(
            name,
            "no rule takes bits of these types".to_owned(),
        )),
    }
}

/// The type ClickHouse gives a bit function of two integers: signed if either is, as wide as the wider.
fn combined(left: &ClickHouseType, right: &ClickHouseType) -> Option<ClickHouseType> {
    Some(ClickHouseType::integer(
        left.signed()? || right.signed()?,
        left.bits()?.max(right.bits()?),
    ))
}

/// `value` as DuckDB SQL of `target`, wrapped modulo 2^bits as ClickHouse converts it where its values may not fit.
fn in_type(value: &Emitted, target: &ClickHouseType) -> Option<String> {
    if let Some(number) = integer_literal(value) {
        return Some(format!(
            "CAST({} AS {})",
            wrapped_constant(number, target)?,
            target.duckdb_name()
        ));
    }
    narrowed(
        (&value.sql, &value.data_type.duckdb_name()),
        range_of(value)?,
        target,
    )
}

/// A refusal of a call no rule takes.
fn refused(name: &str) -> Refusal {
    outside_function(name, "no rule takes these integers here".to_owned())
}

/// `bitAnd`, `bitOr` and `bitXor`: both values in the combined type, then the operation.
fn logical(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [left, right] = integers(name, arguments)?;
    let result = combined(&left.data_type, &right.data_type).ok_or_else(|| refused(name))?;
    let (x, y) = match (in_type(left, &result), in_type(right, &result)) {
        (Some(x), Some(y)) => (x, y),
        _ => return Err(refused(name)),
    };
    let _rule = site.log.rule(BIT_RULE);
    let sql = match name {
        "bitAnd" => format!("({x} & {y})"),
        "bitOr" => format!("({x} | {y})"),
        _ => format!("xor({x}, {y})"),
    };
    Ok(Emitted::typed(sql, result, left.nullable || right.nullable))
}

/// Reverse pairs of hex digits at the operand width, restoring the sign only after reversal.
fn byte_swap(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = integers(name, arguments)?;
    let bits = value.data_type.bits().ok_or_else(|| refused(name))?;
    let x = in_type(value, &value.data_type).ok_or_else(|| refused(name))?;
    let digits = bits / 4;
    let wide = format!(
        "CAST(('0x' || array_to_string(list_reverse(regexp_extract_all(lpad(right(hex({x}), {digits}), {digits}, '0'), '..')), '')) AS HUGEINT)"
    );
    let sql = narrowed(
        (&wide, "HUGEINT"),
        (0, (1i128 << bits) - 1),
        &value.data_type,
    )
    .ok_or_else(|| refused(name))?;
    let _rule = site.log.rule(BIT_RULE);
    Ok(Emitted::typed(sql, value.data_type.clone(), value.nullable))
}

/// `bitNot(x)`: every bit of `x` flipped, in its type.
fn bit_not(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = integers(name, arguments)?;
    let x = in_type(value, &value.data_type).ok_or_else(|| refused(name))?;
    let _rule = site.log.rule(BIT_RULE);
    Ok(Emitted::typed(
        format!("(~ {x})"),
        value.data_type.clone(),
        value.nullable,
    ))
}

/// The guards of a shift by `shift` in a type of `bits`: a negative shift raises, one of `bits` or more gives 0.
fn shift_guards(
    shift: &Emitted,
    (low, high): (i128, i128),
    bits: u8,
    result: &ClickHouseType,
) -> Vec<String> {
    let mut whens: Vec<String> = Vec::new();
    if low < 0 {
        whens.push(format!(
            "WHEN {} < 0 THEN {}",
            shift.sql,
            raise(ARGUMENT_ERROR, result)
        ));
    }
    if high >= i128::from(bits) {
        whens.push(format!("WHEN {} >= {bits} THEN 0", shift.sql));
    }
    whens
}

/// A constant negative shift, which raises for each row: the raise, refused for a value that may be NULL, which no rule shows ClickHouse raising for.
fn negative_shift(
    shift: &Emitted,
    value: &Emitted,
    result: &ClickHouseType,
    name: &str,
) -> Option<Result<Emitted, Refusal>> {
    integer_literal(shift).filter(|shift| *shift < 0)?;
    Some(match value.nullable {
        true => Err(refused(name)),
        false => Ok(Emitted::typed(
            raise(ARGUMENT_ERROR, result),
            result.clone(),
            false,
        )),
    })
}

/// `whens` around `value`, as a CASE when there are any.
fn guarded(whens: &[String], value: Emitted) -> Emitted {
    match whens.is_empty() {
        true => value,
        false => Emitted {
            sql: format!("CASE {} ELSE {} END", whens.join(" "), value.sql),
            bounds: None,
            ..value
        },
    }
}

/// ClickHouse uses an arithmetic right shift for signed values, even inside a rotation.
fn rotate(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value, shift] = integers(name, arguments)?;
    let result = combined(&value.data_type, &shift.data_type).ok_or_else(|| refused(name))?;
    let (Some(bits @ (32 | 64)), Some((_, high)), Some(false)) =
        (result.bits(), range_of(shift), shift.data_type.signed())
    else {
        return Err(refused(name));
    };
    if high >= i128::from(bits) {
        return Err(refused(name));
    }
    let x = in_type(value, &result).ok_or_else(|| refused(name))?;
    let n = as_duckdb(shift, "INTEGER");
    let complement = format!("(({bits} - {n}) % {bits})");
    let (left, right) = match name {
        "bitRotateLeft" => (n, complement),
        _ => (complement, n),
    };
    let wide = format!("CAST({x} AS HUGEINT) * (1::HUGEINT << {left})");
    let (low, high) = result.range().ok_or_else(|| refused(name))?;
    let range = (low << (bits - 1), high << (bits - 1));
    let wrapped = narrowed((&wide, "HUGEINT"), range, &result).ok_or_else(|| refused(name))?;
    let _rule = site.log.rule(BIT_RULE);
    Ok(Emitted::typed(
        format!(
            "CAST({wrapped} | ({x} >> {right}) AS {})",
            result.duckdb_name()
        ),
        result,
        value.nullable || shift.nullable,
    ))
}

/// `bitShiftLeft(x, n)`: `x * 2^n` wrapped into the combined type, 0 for `n` of its width or more, raising for a negative `n`.
fn shift_left(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value, shift] = integers(name, arguments)?;
    let result = combined(&value.data_type, &shift.data_type).ok_or_else(|| refused(name))?;
    let (bits, (low, high), range) = match (result.bits(), range_of(shift), range_of(value)) {
        (Some(bits), Some(shifts), Some(range)) => (bits, shifts, range),
        _ => return Err(refused(name)),
    };
    let nullable = value.nullable || shift.nullable;
    if let Some(negative) = negative_shift(shift, value, &result, name) {
        return negative;
    }
    let _rule = site.log.rule(BIT_RULE);
    if low >= i128::from(bits) {
        return Ok(Emitted {
            bounds: Some((0, 0)),
            ..Emitted::typed("0".to_owned(), result, nullable)
        });
    }
    let most = u32::try_from(high.clamp(0, i128::from(bits) - 1)).unwrap_or_default();
    let factor = 1i128 << most;
    let (Some(least), Some(greatest)) = (range.0.checked_mul(factor), range.1.checked_mul(factor))
    else {
        return Err(refused(name));
    };
    let exact = (range.0.min(least), range.1.max(greatest));
    let working = match integer_literal(shift) {
        Some(_) => holding_type(exact).unwrap_or("HUGEINT"),
        None => "HUGEINT",
    };
    let wide = match integer_literal(shift) {
        Some(shift) => format!("{} * {}", as_duckdb(value, working), 1i128 << shift),
        None => format!(
            "{} * (CAST(1 AS {working}) << {})",
            as_duckdb(value, working),
            shift.sql
        ),
    };
    let shifted = integer_result((&wide, working), exact, (result, nullable), name)?;
    Ok(guarded(
        &shift_guards(shift, (low, high), bits, &shifted.data_type),
        shifted,
    ))
}

/// `bitShiftRight(x, n)`: `x` in the combined type shifted right arithmetically, 0 for `n` of its width or more, raising for a negative `n`.
fn shift_right(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value, shift] = integers(name, arguments)?;
    let result = combined(&value.data_type, &shift.data_type).ok_or_else(|| refused(name))?;
    let (Some(bits), Some((low, high)), Some(x)) =
        (result.bits(), range_of(shift), in_type(value, &result))
    else {
        return Err(refused(name));
    };
    let nullable = value.nullable || shift.nullable;
    if let Some(negative) = negative_shift(shift, value, &result, name) {
        return negative;
    }
    let _rule = site.log.rule(BIT_RULE);
    if low >= i128::from(bits) {
        return Ok(Emitted::typed("0".to_owned(), result, nullable));
    }
    let sql = match integer_literal(shift) {
        Some(_) => format!("({x} >> {})", shift.sql),
        None => format!("CAST({x} >> {} AS {})", shift.sql, result.duckdb_name()),
    };
    Ok(guarded(
        &shift_guards(shift, (low, high), bits, &result),
        Emitted::typed(sql, result, nullable),
    ))
}

/// `bitTest(x, n)`, `bitTestAll(x, n, ...)` and `bitTestAny(x, n, ...)`: whether bit `n` of `x`, counted from 0 at its width, is set; a position outside the width raises, for each row in `bitTest` and, when it is a constant, for the whole query in `bitTestAll` and `bitTestAny`. ClickHouse rejects a signed position in `bitTestAll` and `bitTestAny` when it analyses the query, which is refused.
fn test(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let (value, positions) = match arguments {
        [value, positions @ ..]
            if !positions.is_empty() && (!matches!(name, "bitTest") || positions.len() == 1) =>
        {
            (value, positions)
        }
        _ => return Err(refused(name)),
    };
    let signed = positions
        .iter()
        .any(|position| position.data_type.signed() != Some(false));
    if !integral(value) || !positions.iter().all(integral) || !matches!(name, "bitTest") && signed {
        return Err(refused(name));
    }
    let (Some(bits), Some(x)) = (value.data_type.bits(), in_type(value, &value.data_type)) else {
        return Err(refused(name));
    };
    let _rule = site.log.rule(BIT_RULE);
    let mut outside: Vec<String> = Vec::new();
    let mut tests: Vec<String> = Vec::new();
    let result = ClickHouseType::integer(false, 8);
    for position in positions {
        let (low, high) = range_of(position).ok_or_else(|| refused(name))?;
        let constant_outside = integer_literal(position)
            .is_some_and(|position| position < 0 || position >= i128::from(bits));
        match (constant_outside, name, value.nullable) {
            (false, _, _) => {}
            (true, "bitTest", false) => {
                return Ok(Emitted::typed(
                    raise(ARGUMENT_ERROR, &result),
                    result,
                    false,
                ));
            }
            (true, "bitTest", true) => return Err(refused(name)),
            (true, _, _) => {
                site.scope.reject(ARGUMENT_ERROR);
                return Ok(Emitted::typed(
                    raise(ARGUMENT_ERROR, &result),
                    result,
                    false,
                ));
            }
        }
        if low < 0 {
            outside.push(format!("{} < 0", position.sql));
        }
        if high >= i128::from(bits) {
            outside.push(format!("{} >= {bits}", position.sql));
        }
        tests.push(format!("(({x} >> {}) & 1) = 1", position.sql));
    }
    let joined = match name {
        "bitTestAny" => tests.join(" OR "),
        _ => tests.join(" AND "),
    };
    let nullable = arguments.iter().any(|argument| argument.nullable);
    let tested = predicate(joined, nullable);
    if outside.is_empty() {
        return Ok(tested);
    }
    Ok(Emitted::typed(
        format!(
            "CASE WHEN {} THEN {} ELSE {} END",
            outside.join(" OR "),
            raise(ARGUMENT_ERROR, &result),
            tested.sql
        ),
        result,
        nullable,
    ))
}

/// `bitCount(x)`: the set bits of `x` at its width, as a `UInt8`.
fn bit_count(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = integers(name, arguments)?;
    let (Some(bits), Some(x)) = (value.data_type.bits(), in_type(value, &value.data_type)) else {
        return Err(refused(name));
    };
    let _rule = site.log.rule(BIT_RULE);
    Ok(Emitted {
        bounds: Some((0, i128::from(bits))),
        ..Emitted::typed(
            format!("CAST(bit_count({x}) AS UTINYINT)"),
            ClickHouseType::integer(false, 8),
            value.nullable,
        )
    })
}

/// `bitHammingDistance(x, y)`: the bits in which `x` and `y` differ, each extended to 64 bits as its sign has it.
fn hamming(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [left, right] = integers(name, arguments)?;
    let wide = ClickHouseType::integer(true, 64);
    let (Some(x), Some(y)) = (in_type(left, &wide), in_type(right, &wide)) else {
        return Err(refused(name));
    };
    let _rule = site.log.rule(BIT_RULE);
    Ok(Emitted {
        bounds: Some((0, 64)),
        ..Emitted::typed(
            format!("CAST(bit_count(xor({x}, {y})) AS UTINYINT)"),
            ClickHouseType::integer(false, 8),
            left.nullable || right.nullable,
        )
    })
}

/// The type `reinterpretAsT` gives, `None` for another name.
fn reinterpreted_type(name: &str) -> Option<ClickHouseType> {
    let base = name.strip_prefix("reinterpretAs")?;
    match base {
        "Date" => return Some(ClickHouseType::Date),
        "DateTime" => return Some(ClickHouseType::DateTime),
        _ => {}
    }
    let (signed, bits) = match base.strip_prefix('U') {
        Some(rest) => (false, rest.strip_prefix("Int")?),
        None => (true, base.strip_prefix("Int")?),
    };
    match bits {
        "8" => Some(ClickHouseType::integer(signed, 8)),
        "16" => Some(ClickHouseType::integer(signed, 16)),
        "32" => Some(ClickHouseType::integer(signed, 32)),
        "64" => Some(ClickHouseType::integer(signed, 64)),
        "128" if !signed => Some(ClickHouseType::integer(false, 128)),
        _ => None,
    }
}

/// `reinterpretAsT(x)` of an integer: the bytes of `x` read as `T`, zero bytes added above a narrower `x`, the low bytes of a wider one kept, which are `x` modulo 2^width; a value without its sign bit set needs no bytes added.
fn reinterpret(
    name: &str,
    target: ClickHouseType,
    arguments: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [value] = integers(name, arguments)?;
    let storage = match target {
        ClickHouseType::Date => &ClickHouseType::integer(false, 16),
        ClickHouseType::DateTime => &ClickHouseType::integer(false, 32),
        _ => &target,
    };
    let (Some(bits), Some(width)) = (value.data_type.bits(), storage.bits()) else {
        return Err(refused(name));
    };
    let raw = if width > bits {
        let unsigned =
            in_type(value, &ClickHouseType::integer(false, bits)).ok_or_else(|| refused(name))?;
        format!("CAST({unsigned} AS {})", storage.duckdb_name())
    } else {
        in_type(value, storage).ok_or_else(|| refused(name))?
    };
    let sql = match target {
        ClickHouseType::Date => format!("(DATE '1970-01-01' + CAST({raw} AS INTEGER))"),
        ClickHouseType::DateTime => format!("make_timestamp(CAST({raw} AS BIGINT) * 1000000)"),
        _ => raw,
    };
    let _rule = site.log.rule(BIT_RULE);
    Ok(Emitted::typed(sql, target, value.nullable))
}
