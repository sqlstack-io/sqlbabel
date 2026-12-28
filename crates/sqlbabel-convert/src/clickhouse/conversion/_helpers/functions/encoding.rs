//! `hex` and `bin`: a string's bytes, a `FixedString`'s zero bytes included, or an integer's two's complement bits at its width without leading zero bytes.

use std::fmt::Write;

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::literals::{
    predicate, raise, text_constant,
};
use crate::clickhouse::conversion::_helpers::expressions::operators::nothing;
use crate::clickhouse::conversion::_helpers::functions::numbers::{exactly, integral};
use crate::clickhouse::conversion::_helpers::support::integers::{
    integer_literal, narrowed, range_of, wrapped_constant,
};
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::outside_function;
use crate::clickhouse::conversion::constants::{ENCODING_RULE, IPV4_TEXT, UNREAD_TEXT_ERROR};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted, Literal};

/// An encoding function by name, `None` for a name no rule here converts.
pub(crate) fn encoding_call(
    name: &str,
    arguments: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let binary = match name {
        "hex" => false,
        "bin" => true,
        "MACNumToString" | "MACStringToNum" | "MACStringToOUI" => {
            return Some(mac(name, arguments, site));
        }
        "IPv4NumToString"
        | "IPv4NumToStringClassC"
        | "INET_NTOA"
        | "IPv4StringToNum"
        | "IPv4StringToNumOrNull"
        | "IPv4StringToNumOrDefault"
        | "INET_ATON"
        | "isIPv4String" => return Some(ipv4(name, arguments, site)),
        _ => return None,
    };
    Some(encoded(name, binary, arguments, site))
}

/// ClickHouse writes the low six bytes and reads pairs at fixed byte positions.
fn mac(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = exactly(name, arguments)?;
    let number = ClickHouseType::integer(false, 64);
    let x = &value.sql;
    let _rule = site.log.rule(ENCODING_RULE);
    let width = match (name, &value.data_type) {
        ("MACNumToString", ty) if *ty == number => {
            return Ok(Emitted::typed(
                format!(
                    "array_to_string(regexp_extract_all(lpad(right(hex({x}), 12), 12, '0'), '..'), ':')"
                ),
                ClickHouseType::String,
                value.nullable,
            ));
        }
        ("MACStringToOUI", ClickHouseType::String) => 8,
        ("MACStringToNum", ClickHouseType::String) => 17,
        _ => {
            return Err(outside_function(
                name,
                "expected UInt64 to format or String to read".to_owned(),
            ));
        }
    };
    let bytes = format!("octet_length(encode({x}))");
    let digits = format!("regexp_replace(left({x}, {width}), '[:-]', '', 'g')");
    let pattern = format!("([0-9a-fA-F]{{2}}[:-]){{{}}}[0-9a-fA-F]{{2}}", width / 3);
    let failure = raise(UNREAD_TEXT_ERROR, &number);
    Ok(Emitted::typed(
        format!(
            "CASE WHEN {x} IS NULL THEN NULL WHEN {bytes} NOT BETWEEN {width} AND 17 THEN 0::UBIGINT WHEN regexp_full_match(left({x}, {width}), '{pattern}') THEN CAST(('0x' || {digits}) AS UBIGINT) ELSE {failure} END"
        ),
        number,
        value.nullable,
    ))
}

/// IPv4 numeric functions use network byte order and reject octets padded with zeros.
fn ipv4(name: &str, arguments: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = exactly(name, arguments)?;
    let number = ClickHouseType::integer(false, 32);
    let x = &value.sql;
    let write = matches!(
        name,
        "IPv4NumToString" | "IPv4NumToStringClassC" | "INET_NTOA"
    );
    let expected = if write {
        &number
    } else {
        &ClickHouseType::String
    };
    if &value.data_type != expected {
        return Err(outside_function(
            name,
            format!("expected {}", expected.written()),
        ));
    }
    let _rule = site.log.rule(ENCODING_RULE);
    if write {
        let mut parts: Vec<String> = Vec::new();
        for shift in [24, 16, 8, 0] {
            if shift == 0 && matches!(name, "IPv4NumToStringClassC") {
                parts.push("'xxx'".to_owned());
            } else {
                parts.push(format!(
                    "CAST((({x}) >> {shift}) & 255::UINTEGER AS VARCHAR)"
                ));
            }
        }
        return Ok(Emitted::typed(
            format!("({})", parts.join(" || '.' || ")),
            ClickHouseType::String,
            value.nullable,
        ));
    }
    let valid = format!("regexp_full_match({x}, '{IPV4_TEXT}')");
    if matches!(name, "isIPv4String") {
        return Ok(predicate(valid, value.nullable));
    }
    let fallback = match name {
        "IPv4StringToNumOrNull" => "NULL".to_owned(),
        "IPv4StringToNumOrDefault" => "0::UINTEGER".to_owned(),
        _ => raise(UNREAD_TEXT_ERROR, &number),
    };
    let parts: Vec<_> = [24, 16, 8, 0]
        .into_iter()
        .enumerate()
        .map(|(i, shift)| {
            format!(
                "(CAST(split_part({x}, '.', {}) AS UINTEGER) << {shift})",
                i + 1
            )
        })
        .collect();
    let packed = parts.join(" | ");
    Ok(Emitted::typed(
        format!("CASE WHEN {x} IS NULL THEN NULL WHEN {valid} THEN {packed} ELSE {fallback} END"),
        number,
        value.nullable || matches!(name, "IPv4StringToNumOrNull"),
    ))
}

/// `hex(x)` or `bin(x)`, in upper-case hex digits or in bits; an integer column is written at its type's full width, then every leading zero byte but the last dropped.
fn encoded(
    name: &str,
    binary: bool,
    arguments: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [value] = exactly(name, arguments)?;
    let refused = || {
        outside_function(
            name,
            format!("no rule takes {name} of {}", value.data_type.written()),
        )
    };
    let function = match binary {
        true => "bin",
        false => "hex",
    };
    if value.data_type == ClickHouseType::Nothing {
        return Ok(nothing());
    }
    if value.data_type.is_text() {
        let _rule = site.log.rule(ENCODING_RULE);
        if let Some(Literal::Text(text)) = &value.literal {
            return Ok(text_constant(&digits(text.as_bytes(), binary)));
        }
        return Ok(Emitted::typed(
            format!("{function}({})", value.sql),
            ClickHouseType::String,
            value.nullable,
        ));
    }
    let bits = match value.data_type.bits() {
        Some(bits) if integral(value) => bits,
        _ => return Err(refused()),
    };
    let unsigned = ClickHouseType::integer(false, bits);
    let _rule = site.log.rule(ENCODING_RULE);
    if let Some(number) = integer_literal(value) {
        let bytes = u64::try_from(wrapped_constant(number, &unsigned).ok_or_else(refused)?)
            .map_err(|_| refused())?
            .to_be_bytes();
        let first = bytes
            .iter()
            .position(|byte| *byte != 0)
            .unwrap_or(bytes.len() - 1);
        return Ok(text_constant(&digits(&bytes[first..], binary)));
    }
    let value_bits = narrowed(
        (&value.sql, &value.data_type.duckdb_name()),
        range_of(value).ok_or_else(refused)?,
        &unsigned,
    )
    .ok_or_else(refused)?;
    let sql = match binary {
        true => format!(
            "regexp_replace(format('{{:0{bits}b}}', {value_bits}), '^(0{{8}})+(.{{8}})', '\\2')"
        ),
        false => format!(
            "regexp_replace(format('{{:0{}X}}', {value_bits}), '^(00)+(..)', '\\2')",
            bits / 4
        ),
    };
    Ok(Emitted::typed(sql, ClickHouseType::String, value.nullable))
}

/// `bytes` as upper-case hex digits or bits, two or eight to a byte.
fn digits(bytes: &[u8], binary: bool) -> String {
    let mut written = String::new();
    for byte in bytes {
        let _ = match binary {
            true => write!(written, "{byte:08b}"),
            false => write!(written, "{byte:02X}"),
        };
    }
    written
}
