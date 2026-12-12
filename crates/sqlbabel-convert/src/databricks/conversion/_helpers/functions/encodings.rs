//! Encodings of strings and byte strings: base64, hex and URL escapes, as Java's encoders and decoders write and read them.

use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::functions::arrays::captured;
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::_helpers::functions::strings::utf16_units;
use crate::databricks::conversion::constants::{
    ASCII_CHARSET, ASCII_HEX, BASE64_ALPHABET, BASE64_LINE, BASE64_READING_ERROR,
    BASE64_UNIT_ERROR, BASE64_UNITS, BASE64_UNPADDED, CHARSET_ERROR, CHARSETS, HEX_MIXED_ERROR,
    HEX_READING_ERROR, HEX_TEXT, LAMBDA_ELEMENT, ODD_HEX_ERROR, ODD_HEX_TEXT,
    REPLACEMENT_CHARACTER, SUPPLEMENTARY_CHARACTER, UNCODED_CHARSET_ERROR, URL_DIGIT_ERROR,
    URL_ESCAPE_ERROR, URL_JAVA_DIGITS, URL_MALFORMED_ESCAPE, UTF8_CHARSET, UTF8_MALFORMED,
    UTF8_SEQUENCE, UTF16BE_CHARSET,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted};

/// The rewrite of the encoding function `name`, `None` when none handles it.
pub(crate) fn encoding_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "BASE64" => base64,
        "UNBASE64" => unbase64,
        "UNHEX" => unhex,
        "TRY_TO_BINARY" => try_to_binary,
        "TO_BINARY" => to_binary,
        "URL_ENCODE" => url_encode,
        "URL_DECODE" => |values| url_decode(values, false),
        "TRY_URL_DECODE" => |values| url_decode(values, true),
        "ENCODE" => |values| charset_coded(values, true),
        "DECODE" => |values| charset_coded(values, false),
        _ => return None,
    };
    Some(rewrite)
}

/// `BASE64` of a string's UTF-8 bytes or of a byte string, in lines of 76 characters broken with CR LF.
fn base64(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    let bytes = match value.data_type {
        DatabricksType::String => format!("encode({})", value.sql),
        DatabricksType::Binary => value.sql.clone(),
        _ => return None,
    };
    if captured(&value.sql) {
        return None;
    }
    let encoded = format!("to_base64({bytes})");
    Some(typed(
        format!(
            "array_to_string(list_transform(range(0, length({encoded}), {BASE64_LINE}), \
             lambda {LAMBDA_ELEMENT}: substr({encoded}, {LAMBDA_ELEMENT} + 1, {BASE64_LINE})), chr(13) || chr(10))"
        ),
        DatabricksType::String,
    ))
}

/// `UNBASE64(s)` as Java's MIME decoder reads it: characters outside the alphabet are skipped, padding may be left off; other shapes raise.
fn unbase64(values: &[Emitted]) -> Option<Emitted> {
    let [text] = values else { return None };
    if text.data_type != DatabricksType::String {
        return None;
    }
    let kept = format!("regexp_replace({}, '{BASE64_ALPHABET}', '', 'g')", text.sql);
    Some(typed(
        format!(
            "(CASE WHEN {kept} IS NULL THEN NULL \
             WHEN regexp_full_match({kept}, '{BASE64_UNITS}') THEN from_base64({kept}) \
             WHEN regexp_full_match({kept}, '{BASE64_UNPADDED}') \
             THEN from_base64({kept} || repeat('=', (4 - length({kept}) % 4) % 4)) \
             WHEN regexp_matches({kept}, '=[^=]') OR (NOT contains({kept}, '=') AND length({kept}) % 4 = 1) \
             THEN CAST(error('{ARGUMENT_REJECTED}: {BASE64_UNIT_ERROR}') AS BLOB) \
             ELSE CAST(error('{BASE64_READING_ERROR}') AS BLOB) END)"
        ),
        DatabricksType::Binary,
    ))
}

/// `UNHEX(s)`: the bytes of hex digits, a leading 0 added to an odd count, NULL for any other character.
fn unhex(values: &[Emitted]) -> Option<Emitted> {
    let [text] = values else { return None };
    if text.data_type != DatabricksType::String {
        return None;
    }
    let s = &text.sql;
    Some(typed(
        format!(
            "(CASE WHEN regexp_full_match({s}, '{HEX_TEXT}') \
             THEN unhex(CASE WHEN length({s}) % 2 = 1 THEN '0' || {s} ELSE {s} END) END)"
        ),
        DatabricksType::Binary,
    ))
}

/// `TRY_TO_BINARY(s)`: UNHEX's bytes or NULL, raising for an odd count of hex digits, which Databricks was recorded reading otherwise.
fn try_to_binary(values: &[Emitted]) -> Option<Emitted> {
    let [text] = values else { return None };
    let decoded = unhex(values)?;
    Some(typed(
        format!(
            "(CASE WHEN regexp_full_match({s}, '{ODD_HEX_TEXT}') THEN {raise} ELSE {decoded} END)",
            s = text.sql,
            raise = raised(ODD_HEX_ERROR),
            decoded = decoded.sql
        ),
        DatabricksType::Binary,
    ))
}

/// `TO_BINARY(s)` of an even count of hex digits as UNHEX reads them; other text without a character above U+FFFF raises as Databricks does, text starting with a non-ASCII character and holding one above U+FFFF is NULL as recorded, any other raises loudly.
fn to_binary(values: &[Emitted]) -> Option<Emitted> {
    let [text] = values else { return None };
    if text.data_type != DatabricksType::String {
        return None;
    }
    let s = &text.sql;
    let decoded = try_to_binary(values)?;
    Some(typed(
        format!(
            "(CASE WHEN {s} IS NULL OR regexp_full_match({s}, '{HEX_TEXT}') THEN {decoded} \
             WHEN NOT regexp_matches({s}, '{SUPPLEMENTARY_CHARACTER}') THEN CAST(error('{ARGUMENT_REJECTED}: {HEX_READING_ERROR}') AS BLOB) \
             WHEN regexp_matches({s}, '^[^\\x00-\\x7f]') THEN CAST(NULL AS BLOB) \
             ELSE CAST(error('{HEX_MIXED_ERROR}') AS BLOB) END)",
            decoded = decoded.sql
        ),
        DatabricksType::Binary,
    ))
}

/// `URL_ENCODE(s)` as Java's URLEncoder: DuckDB's escapes, with a space as `+`, `*` kept and `~` escaped.
fn url_encode(values: &[Emitted]) -> Option<Emitted> {
    let [text] = values else { return None };
    if text.data_type != DatabricksType::String {
        return None;
    }
    Some(typed(
        format!(
            "replace(replace(replace(url_encode({}), '%20', '+'), '%2A', '*'), '~', '%7E')",
            text.sql
        ),
        DatabricksType::String,
    ))
}

/// `URL_DECODE(s)` as Java's URLDecoder: `+` is a space; a malformed escape raises, or with `try` gives NULL.
fn url_decode(values: &[Emitted], try_decode: bool) -> Option<Emitted> {
    let [text] = values else { return None };
    if text.data_type != DatabricksType::String {
        return None;
    }
    let s = &text.sql;
    let malformed = match try_decode {
        true => "NULL".to_owned(),
        false => format!("CAST(error('{ARGUMENT_REJECTED}: {URL_ESCAPE_ERROR}') AS VARCHAR)"),
    };
    Some(typed(
        format!(
            "(CASE WHEN regexp_matches({s}, '{URL_JAVA_DIGITS}') THEN CAST(error('{URL_DIGIT_ERROR}') AS VARCHAR) \
             WHEN regexp_matches({s}, '{URL_MALFORMED_ESCAPE}') THEN {malformed} \
             ELSE url_decode(replace({s}, '+', ' ')) END)"
        ),
        DatabricksType::String,
    ))
}

/// `ENCODE(s, charset)` with `encode`, else `DECODE(b, charset)`: in UTF-8, in US-ASCII for ASCII text or bytes, and for `ENCODE` in UTF-16BE; NULL before the charset is read, raising for any other charset or for US-ASCII of anything else.
fn charset_coded(values: &[Emitted], encode: bool) -> Option<Emitted> {
    let [value, charset] = values else {
        return None;
    };
    let v = &value.sql;
    let ascii_text = format!("NOT regexp_matches({v}, '[^\\x00-\\x7F]')");
    let (sql, ascii, utf16) = match (value.data_type, encode) {
        (DatabricksType::String, true) => (format!("encode({v})"), ascii_text, utf16be_encoded(v)),
        (DatabricksType::Binary, false) if !captured(v) => (
            replaced_utf8(v),
            format!("regexp_full_match(hex({v}), '{ASCII_HEX}')"),
            None,
        ),
        (DatabricksType::String, false) => (v.clone(), ascii_text, None),
        _ => return None,
    };
    if charset.data_type != DatabricksType::String {
        return None;
    }
    let c = &charset.sql;
    let named: Vec<String> = CHARSETS.iter().map(|name| format!("'{name}'")).collect();
    let data_type = match encode {
        true => DatabricksType::Binary,
        false => DatabricksType::String,
    };
    let utf16 = utf16
        .map(|utf16| format!("WHEN lower({c}) = '{UTF16BE_CHARSET}' THEN {utf16} "))
        .unwrap_or_default();
    Some(typed(
        format!(
            "(CASE WHEN {v} IS NULL OR {c} IS NULL THEN NULL \
             WHEN lower({c}) = '{UTF8_CHARSET}' THEN {sql} \
             WHEN lower({c}) = '{ASCII_CHARSET}' AND {ascii} THEN {sql} \
             {utf16}\
             WHEN lower({c}) IN ({}) THEN error('{UNCODED_CHARSET_ERROR}') \
             ELSE error('{ARGUMENT_REJECTED}: {CHARSET_ERROR}') END)",
            named.join(", ")
        ),
        data_type,
    ))
}

/// The bytes of `text` in UTF-16BE: each UTF-16 code unit, a character above U+FFFF as its two surrogates, high byte first; `None` where `text` names a lambda parameter, which DuckDB misreads inside lambdas of the same name.
fn utf16be_encoded(text: &str) -> Option<String> {
    if captured(text) {
        return None;
    }
    let e = LAMBDA_ELEMENT;
    Some(format!(
        "(CASE WHEN {text} = '' THEN encode({text}) \
         ELSE from_hex(array_to_string(list_transform({}, lambda {e}: printf('%04X', {e})), '')) END)",
        utf16_units(text)
    ))
}

/// The text of `bytes` as Java decodes UTF-8: each sequence Java reads as malformed, or each other byte, as U+FFFD.
fn replaced_utf8(bytes: &str) -> String {
    let e = LAMBDA_ELEMENT;
    format!(
        "(CASE WHEN regexp_full_match(hex({bytes}), '(?:{UTF8_SEQUENCE})*') THEN decode({bytes}) \
         ELSE array_to_string(list_transform(regexp_extract_all(hex({bytes}), '{UTF8_SEQUENCE}|{UTF8_MALFORMED}|[0-9A-F]{{2}}'), \
         lambda {e}: CASE WHEN regexp_full_match({e}, '{UTF8_SEQUENCE}') THEN decode(from_hex({e})) \
         ELSE chr({REPLACEMENT_CHARACTER}) END), '') END)"
    )
}
