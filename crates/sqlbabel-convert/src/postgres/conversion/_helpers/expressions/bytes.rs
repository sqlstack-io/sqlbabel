//! `bytea` as DuckDB BLOB: input text folded at convert time, the binary string functions through each byte's hex digits.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::{guarded, rejected};
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::expressions::strings::{
    at_least, is_text_like, literal_integer, overlay_checks, raising, text_concat, text_sql, wrong,
};
use crate::postgres::conversion::_helpers::expressions::texts::text_value;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{outside, refused_function};
use crate::postgres::conversion::_helpers::support::typing::CastTarget;
use crate::postgres::conversion::constants::{
    BASE64_DATA_ERROR, BASE64_LINE, BASE64_TEXT_CHARACTERS, BYTE_INDEX_ERROR, BYTEA_FUNCTIONS,
    BYTEA_RULE, CRC32_POLYNOMIAL, CRC32C_POLYNOMIAL, ENCODING_ERROR, HEX_DATA_ERROR,
    HEX_TEXT_CHARACTERS, NEGATIVE_SUBSTRING_ERROR, NEW_BIT_ERROR, PLAIN_BASE64_TEXT,
    PLAIN_HEX_TEXT, SHARED_BYTEA_FUNCTIONS, UNESCAPED_BYTES, UNREAD_DECODE_ERROR,
    UNREAD_ESCAPE_ERROR,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// The bytes PostgreSQL's `bytea` input reads from `text`: `\x` and hex pairs, whitespace between pairs, or the escape format; `None` where it raises.
pub(crate) fn bytea_input(text: &str) -> Option<Vec<u8>> {
    if let Some(hex) = text.strip_prefix("\\x") {
        let digits: Vec<char> = hex.chars().collect();
        let mut bytes: Vec<u8> = Vec::new();
        let mut index = 0;
        while index < digits.len() {
            if matches!(digits[index], ' ' | '\t' | '\n' | '\r') {
                index += 1;
                continue;
            }
            let high = digits[index].to_digit(16)?;
            let low = digits.get(index + 1)?.to_digit(16)?;
            bytes.push((high * 16 + low) as u8);
            index += 2;
        }
        return Some(bytes);
    }
    let raw = text.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len());
    let mut index = 0;
    while index < raw.len() {
        match (raw[index], raw.get(index + 1..index + 4)) {
            (b'\\', _) if raw.get(index + 1) == Some(&b'\\') => {
                bytes.push(b'\\');
                index += 2;
            }
            (b'\\', Some([a @ b'0'..=b'3', b @ b'0'..=b'7', c @ b'0'..=b'7'])) => {
                bytes.push((a - b'0') * 64 + (b - b'0') * 8 + (c - b'0'));
                index += 4;
            }
            (b'\\', _) => return None,
            (byte, _) => {
                bytes.push(byte);
                index += 1;
            }
        }
    }
    Some(bytes)
}

/// `bytes` as a DuckDB BLOB literal, printable ASCII as it is and every other byte as `\xHH`.
pub(crate) fn bytea_constant(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len());
    for byte in bytes {
        match byte {
            b' '..=b'~' if *byte != b'\\' => text.push(char::from(*byte)),
            _ => text.push_str(&format!("\\x{byte:02X}")),
        }
    }
    format!("CAST({} AS BLOB)", quoted_text(&text))
}

/// Whether `sql` is one BLOB literal as [`bytea_constant`] writes it, which DuckDB folds to a constant.
pub(crate) fn is_bytea_constant(sql: &str) -> bool {
    sql.strip_prefix("CAST('")
        .and_then(|rest| rest.strip_suffix("' AS BLOB)"))
        .is_some_and(|inner| !inner.replace("''", "").contains('\''))
}

/// The SQL of a `bytea` argument: a `bytea`, a NULL, or a string literal read as `bytea`, as PostgreSQL resolves an unknown.
pub(crate) fn bytea_sql(value: &Emitted) -> Option<String> {
    match (&value.literal, value.data_type) {
        (_, PostgresType::Bytea | PostgresType::Null) => Some(value.sql.clone()),
        (Some(Literal::Text(_)), _) => {
            text_value_sql(value, CastTarget::Exact(PostgresType::Bytea))
        }
        _ => None,
    }
}

/// A string literal read as `target`, as SQL.
fn text_value_sql(value: &Emitted, target: CastTarget) -> Option<String> {
    match &value.literal {
        Some(Literal::Text(text)) => text_value(text, target).map(|folded| folded.sql),
        _ => None,
    }
}

/// `x || y` where a side is `bytea`: bytes joined, or beside typed text the bytes' hex output joined as text.
pub(crate) fn bytea_concat(
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let typed_text = |value: &Emitted| is_text_like(value) && value.literal.is_none();
    if typed_text(left) || typed_text(right) {
        return text_concat(left, right, site);
    }
    let _rule = site.log.rule(BYTEA_RULE);
    match (bytea_sql(left), bytea_sql(right)) {
        (Some(a), Some(b)) => Ok(typed(format!("({a} || {b})"), PostgresType::Bytea)),
        _ => Err(outside(
            "concat",
            format!(
                "PostgreSQL has no || of {} and {}",
                left.data_type.name(),
                right.data_type.name()
            ),
        )),
    }
}

/// The binary string functions; `None` when `name` is none or, for a name text shares, no argument is `bytea`.
pub(crate) fn bytea_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let has_bytea = args
        .iter()
        .any(|value| value.data_type == PostgresType::Bytea);
    let only = BYTEA_FUNCTIONS.contains(&name);
    if !(only || (has_bytea && SHARED_BYTEA_FUNCTIONS.contains(&name))) {
        return None;
    }
    let _rule = site.log.rule(BYTEA_RULE);
    Some(bytea_call(name, args))
}

/// One binary string function, its arguments typed as PostgreSQL resolves them.
fn bytea_call(name: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    use PostgresType as T;
    let bytes: Option<Vec<String>> = args.iter().map(bytea_sql).collect();
    let is_int = |value: &Emitted| matches!(value.data_type, T::SmallInt | T::Integer | T::Null);
    let is_index = |value: &Emitted| is_int(value) || value.data_type == T::BigInt;
    let first = args.first().and_then(bytea_sql);
    let integer = |sql: String| Ok(typed(format!("CAST({sql} AS INTEGER)"), T::Integer));
    let blob = |sql: String| Ok(typed(sql, T::Bytea));
    match (name, args, bytes.as_deref()) {
        ("length" | "octet_length", [_], Some([x])) => integer(format!("octet_length({x})")),
        ("bit_length", [_], Some([x])) => integer(format!("8 * octet_length({x})")),
        ("bit_count", [_], Some([x])) => Ok(typed(
            format!("bit_count(CAST({x} || '\\x00'::BLOB AS BIT))"),
            T::BigInt,
        )),
        ("md5", [_], Some([x])) => Ok(typed(format!("md5({x})"), T::Text)),
        ("sha256", [_], Some([x])) => blob(format!("unhex(sha256({x}))")),
        ("crc32", [_], Some([x])) => Ok(typed(crc(x, CRC32_POLYNOMIAL), T::BigInt)),
        ("crc32c", [_], Some([x])) => Ok(typed(crc(x, CRC32C_POLYNOMIAL), T::BigInt)),
        ("reverse", [_], Some([x])) => blob(format!(
            "unhex(array_to_string(list_reverse(regexp_extract_all(hex({x}), '..')), ''))"
        )),
        ("btrim" | "trim" | "ltrim" | "rtrim", [_, _], Some([x, set])) => {
            blob(trimmed(name, x, set))
        }
        ("position", [_, _], Some([haystack, needle])) => {
            Ok(typed(position(haystack, needle), T::Integer))
        }
        ("get_byte", [_, index], _) if is_int(index) && first.is_some() => {
            let x = first.unwrap_or_default();
            let i = &index.sql;
            Ok(typed(
                guarded(
                    args,
                    &[(
                        out_of_bytes(i, &format!("octet_length({x})"), index),
                        rejected(BYTE_INDEX_ERROR),
                    )],
                    &byte_at(&x, i),
                    "INTEGER",
                ),
                T::Integer,
            ))
        }
        ("get_bit", [_, index], _) if is_index(index) && first.is_some() => {
            let x = first.unwrap_or_default();
            let n = &index.sql;
            Ok(typed(
                guarded(
                    args,
                    &[(
                        out_of_bytes(n, &format!("8 * octet_length({x})"), index),
                        rejected(BYTE_INDEX_ERROR),
                    )],
                    &format!(
                        "((({}) >> CAST({n} % 8 AS INTEGER)) & 1)",
                        byte_at(&x, &format!("({n} // 8)"))
                    ),
                    "INTEGER",
                ),
                T::Integer,
            ))
        }
        ("set_byte", [_, index, value], _) if is_int(index) && is_int(value) && first.is_some() => {
            let x = first.unwrap_or_default();
            let i = &index.sql;
            Ok(typed(
                guarded(
                    args,
                    &[(
                        out_of_bytes(i, &format!("octet_length({x})"), index),
                        rejected(BYTE_INDEX_ERROR),
                    )],
                    &spliced(&x, i, &format!("{} & 255", value.sql)),
                    "BLOB",
                ),
                T::Bytea,
            ))
        }
        ("set_bit", [_, index, bit], _) if is_index(index) && is_int(bit) && first.is_some() => {
            let x = first.unwrap_or_default();
            let n = &index.sql;
            let mut checks = vec![(
                out_of_bytes(n, &format!("8 * octet_length({x})"), index),
                rejected(BYTE_INDEX_ERROR),
            )];
            if !matches!(literal_integer(bit), Some(0 | 1)) {
                checks.push((
                    format!("{} NOT IN (0, 1)", bit.sql),
                    rejected(NEW_BIT_ERROR),
                ));
            }
            let byte = format!("({n} // 8)");
            let shift = format!("CAST({n} % 8 AS INTEGER)");
            let updated = format!(
                "({} & ~(1 << {shift})) | ({} << {shift})",
                byte_at(&x, &byte),
                bit.sql
            );
            Ok(typed(
                guarded(args, &checks, &spliced(&x, &byte, &updated), "BLOB"),
                T::Bytea,
            ))
        }
        ("substr" | "substring", [_, start, count @ ..], _)
            if first.is_some() && is_int(start) && count.len() <= 1 && count.iter().all(is_int) =>
        {
            substring(args, &first.unwrap_or_default(), start, count.first())
        }
        ("overlay", [_, placing, from, count @ ..], _)
            if first.is_some() && is_int(from) && count.len() <= 1 && count.iter().all(is_int) =>
        {
            let (x, y) = (first.unwrap_or_default(), bytea_sql(placing));
            let Some(y) = y else {
                return Err(wrong(name, args));
            };
            let n = count
                .first()
                .map_or_else(|| format!("octet_length({y})"), |n| n.sql.clone());
            let f = &from.sql;
            let rest = match count.first() {
                Some(_) => format!("2 * greatest(CAST({f} AS BIGINT) + {n}, 1) - 1"),
                None => format!("2 * (CAST({f} AS BIGINT) + {n}) - 1"),
            };
            let body = format!(
                "unhex(left(hex({x}), 2 * ({f} - 1)) || hex({y}) || substr(hex({x}), {rest}))"
            );
            let checks = overlay_checks(from, &n, !count.is_empty());
            Ok(typed(
                match checks.is_empty() {
                    true => body,
                    false => guarded(args, &checks, &body, "BLOB"),
                },
                T::Bytea,
            ))
        }
        ("encode", [_, format], _) if first.is_some() && is_text_like(format) => {
            encode(args, &first.unwrap_or_default(), format)
        }
        ("decode", [text, format], _) if is_text_like(text) && is_text_like(format) => {
            decode(args, &text_sql(text), format)
        }
        _ => Err(wrong(name, args)),
    }
}

/// SQL true when `index` falls outside `0` to `length` less one; a literal index of 0 or more leaves out the lower bound.
fn out_of_bytes(index: &str, length: &str, value: &Emitted) -> String {
    match literal_integer(value) {
        Some(number) if number >= 0 => format!("{index} >= {length}"),
        _ => format!("({index} < 0 OR {index} >= {length})"),
    }
}

/// The byte of `x` at `index`, counted from 0, as an integer read from its two hex digits.
fn byte_at(x: &str, index: &str) -> String {
    format!("CAST('0x' || substr(hex({x}), 2 * {index} + 1, 2) AS INTEGER)")
}

/// The reflected 32-bit CRC of `x`'s bytes with `polynomial`, one bit at a time, as PostgreSQL's crc32 and crc32c compute it.
fn crc(x: &str, polynomial: &str) -> String {
    format!(
        "CAST(xor(list_reduce(list_transform(range(octet_length({x})), lambda crc_index: {}), \
         lambda crc_value, crc_byte: list_reduce(range(8), lambda crc_bits, crc_step: \
         CASE WHEN crc_bits & 1 = 1 THEN xor(crc_bits >> 1, {polynomial}) ELSE crc_bits >> 1 END, \
         xor(crc_value, crc_byte)), 4294967295), 4294967295) AS BIGINT)",
        byte_at(x, "crc_index")
    )
}

/// `x` with its byte at `index` replaced by the low 8 bits of `value`.
fn spliced(x: &str, index: &str, value: &str) -> String {
    format!(
        "unhex(left(hex({x}), 2 * {index}) || printf('%02X', {value}) || substr(hex({x}), 2 * {index} + 3))"
    )
}

/// `btrim`, `ltrim` or `rtrim` of bytes: an RE2 run of `set`'s byte pairs removed from either end of the hex digits, which a pair aligns at.
fn trimmed(name: &str, x: &str, set: &str) -> String {
    let pairs = format!("'(?:' || regexp_replace(hex({set}), '(..)', '\\1|', 'g') || ')*'");
    let left = |hex: String| format!("regexp_replace({hex}, '^' || {pairs}, '')");
    let right = |hex: String| format!("regexp_replace({hex}, {pairs} || '$', '')");
    let hex = format!("hex({x})");
    let trimmed = match name {
        "ltrim" => left(hex),
        "rtrim" => right(hex),
        _ => right(left(hex)),
    };
    format!("unhex({trimmed})")
}

/// `position(needle in haystack)` on bytes: the shortest run of whole hex pairs before the needle's digits, 0 without one.
fn position(haystack: &str, needle: &str) -> String {
    let (h, n) = (format!("hex({haystack})"), format!("hex({needle})"));
    format!(
        "(CASE WHEN NOT regexp_matches({h}, '^(?:..)*?' || {n}) THEN 0 \
         ELSE CAST(length(regexp_extract({h}, '^((?:..)*?)' || {n}, 1)) // 2 + 1 AS INTEGER) END)"
    )
}

/// `substr(x, s [, n])` on bytes: from byte `s`, positions before 1 counting against `n`, raising for a negative `n`.
fn substring(
    args: &[Emitted],
    x: &str,
    start: &Emitted,
    count: Option<&Emitted>,
) -> Result<Emitted, Refusal> {
    let s = &start.sql;
    let first = match literal_integer(start) {
        Some(value) => value.max(1).to_string(),
        None => at_least(&format!("CAST({s} AS BIGINT)"), 1),
    };
    let Some(count) = count else {
        return Ok(typed(
            format!("unhex(substr(hex({x}), 2 * {first} - 1))"),
            PostgresType::Bytea,
        ));
    };
    let n = &count.sql;
    let length = at_least(&format!("CAST({s} AS BIGINT) + {n} - {first}"), 0);
    let body = format!("unhex(substr(hex({x}), 2 * {first} - 1, 2 * {length}))");
    let checks = match literal_integer(count) {
        Some(value) if value >= 0 => Vec::new(),
        _ => vec![(format!("{n} < 0"), rejected(NEGATIVE_SUBSTRING_ERROR))],
    };
    Ok(typed(
        match checks.is_empty() {
            true => body,
            false => guarded(args, &checks, &body, "BLOB"),
        },
        PostgresType::Bytea,
    ))
}

/// `encode(x, format)`: lower-case hex, base64 broken after every 76 characters, or the escape format of bytes it writes as they are.
fn encode(args: &[Emitted], x: &str, format: &Emitted) -> Result<Emitted, Refusal> {
    let hex = format!("lower(hex({x}))");
    let base64 =
        format!("regexp_replace(to_base64({x}), '(.{{{BASE64_LINE}}})', '\\1' || chr(10), 'g')");
    let escape = raising(
        &[(
            format!("NOT regexp_full_match(hex({x}), '{UNESCAPED_BYTES}')"),
            quoted_text(UNREAD_ESCAPE_ERROR),
        )],
        &format!("decode({x})"),
        "VARCHAR",
    );
    let sql = match &format.literal {
        Some(Literal::Text(name)) => match name.to_ascii_lowercase().as_str() {
            "hex" => hex,
            "base64" => base64,
            "escape" => escape,
            _ => {
                return Err(refused_function(
                    "encode",
                    format!("no rule converts encode to `{name}`, which PostgreSQL rejects"),
                ));
            }
        },
        _ => {
            let f = format!("lower({})", text_sql(format));
            guarded(
                args,
                &[(
                    format!("{f} NOT IN ('hex', 'base64', 'escape')"),
                    rejected(ENCODING_ERROR),
                )],
                &format!(
                    "(CASE {f} WHEN 'hex' THEN {hex} WHEN 'base64' THEN {base64} ELSE {escape} END)"
                ),
                "VARCHAR",
            )
        }
    };
    Ok(typed(sql, PostgresType::Text))
}

/// `decode(t, format)`: hex or base64 in their plain spellings, escape text without a backslash; text PostgreSQL may read otherwise raises.
fn decode(args: &[Emitted], t: &str, format: &Emitted) -> Result<Emitted, Refusal> {
    let unread = quoted_text(UNREAD_DECODE_ERROR);
    let read = |plain: &str, characters: &str, read: &str, error: &str| {
        format!(
            "(CASE WHEN regexp_full_match({t}, '{plain}') THEN {read}({t}) \
             WHEN regexp_full_match({t}, '{characters}') THEN CAST(error({unread}) AS BLOB) \
             ELSE CAST(error({}) AS BLOB) END)",
            rejected(error)
        )
    };
    let hex = read(PLAIN_HEX_TEXT, HEX_TEXT_CHARACTERS, "unhex", HEX_DATA_ERROR);
    let base64 = read(
        PLAIN_BASE64_TEXT,
        BASE64_TEXT_CHARACTERS,
        "from_base64",
        BASE64_DATA_ERROR,
    );
    let escape = raising(
        &[(format!("strpos({t}, '\\') > 0"), unread.clone())],
        &format!("encode({t})"),
        "BLOB",
    );
    let sql = match &format.literal {
        Some(Literal::Text(name)) => match name.to_ascii_lowercase().as_str() {
            "hex" => hex,
            "base64" => base64,
            "escape" => escape,
            _ => {
                return Err(refused_function(
                    "decode",
                    format!("no rule converts decode from `{name}`, which PostgreSQL rejects"),
                ));
            }
        },
        _ => {
            let f = format!("lower({})", text_sql(format));
            guarded(
                args,
                &[(
                    format!("{f} NOT IN ('hex', 'base64', 'escape')"),
                    rejected(ENCODING_ERROR),
                )],
                &format!(
                    "(CASE {f} WHEN 'hex' THEN {hex} WHEN 'base64' THEN {base64} ELSE {escape} END)"
                ),
                "BLOB",
            )
        }
    };
    Ok(typed(sql, PostgresType::Bytea))
}
