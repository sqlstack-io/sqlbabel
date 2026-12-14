//! Render addresses without requiring the DuckDB inet extension.

use crate::snowflake::conversion::_helpers::expressions::scalar::{call_name, convert_expression};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    field, function_construct, list, node_kind, payload_object, require_understood,
};
use crate::snowflake::conversion::constants::IP_TEXT;
use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::{INVALID_IP, INVALID_PREFIX};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

/// Expand a single `::` before masking individual 16-bit words.
fn ipv6_words() -> String {
    let side = |i| {
        format!(
            "CASE WHEN coalesce(string_split(s,'::')[{i}], '') = '' THEN []::VARCHAR[] ELSE string_split(string_split(s,'::')[{i}], ':') END"
        )
    };
    let (left, right) = (side(1), side(2));
    format!(
        "({left}) || list_resize([]::VARCHAR[],8 - len({left}) - len({right}),'0') || ({right})"
    )
}

/// Compress only the first longest zero run, never a single zero.
fn ipv6_text(words: &str) -> String {
    let compressed = "regexp_replace(regexp_replace(CASE WHEN r IS NULL THEN w ELSE regexp_replace(w, ':' || repeat('0:', r), '::') END, '^:([^:])', '\\1'), '([^:]):$', '\\1')";
    format!(
        "list_transform([':' || array_to_string({words}, ':') || ':'], lambda w: list_transform([list_max(list_filter(range(2,9), lambda n: contains(w, ':' || repeat('0:', n))))], lambda r: {compressed})[1])[1]"
    )
}

fn address_sql(input: &str, prefix: Option<&str>, trying: bool) -> String {
    let octet = "(0|[1-9][0-9]?|1[0-9]{2}|2[0-4][0-9]|25[0-5])";
    let dotted = format!("{octet}(\\.{octet}){{3}}");
    let group = "[0-9a-f]{1,4}";
    let bad = if trying {
        "NULL".to_owned()
    } else {
        raised(&tagged_message(INVALID_IP, "Invalid IPADDRESS"))
    };
    let range = raised(&tagged_message(
        INVALID_PREFIX,
        "Invalid IPADDRESS_TRUNC prefix",
    ));
    let mixed = raised("Mixed IPv6 and dotted text is outside the supported domain");
    let mask = |value: &str, bits| {
        let shift = format!("CAST(least({bits}, greatest(0, {bits} * i - p[2])) AS INTEGER)");
        format!("(({value} >> {shift}) << {shift})")
    };
    let v4 = mask("CAST(x AS INTEGER)", 8);
    let v6 = ipv6_text(&format!(
        "list_transform({}, lambda x, i: lower(hex({})))",
        ipv6_words(),
        mask("CAST('0x' || x AS INTEGER)", 16)
    ));
    let max_v4 = if prefix.is_some() { 32 } else { 128 };
    let prefix = prefix.unwrap_or("128");
    format!(
        "list_transform([row(lower({input}), {prefix})], lambda p: list_transform([p[1]], lambda s: CASE \
        WHEN s IS NULL OR p[2] IS NULL THEN NULL \
        WHEN regexp_full_match(s, '{dotted}') THEN CASE WHEN p[2] NOT BETWEEN 0 AND {} THEN {range} ELSE array_to_string(list_transform(string_split(s,'.'), lambda x, i: {v4}), '.') END \
        ELSE list_transform([regexp_replace(s, ':{dotted}$', ':0:0')], lambda h: CASE \
        WHEN regexp_full_match(h, '{group}(:{group}){{7}}') OR (regexp_full_match(h,'({group}(:{group})*)?::({group}(:{group})*)?') AND len(regexp_extract_all(h,'[0-9a-f]+')) < 8) \
        THEN CASE WHEN h <> s THEN {mixed} WHEN p[2] NOT BETWEEN 0 AND 128 THEN {range} ELSE {v6} END \
        ELSE {bad} END)[1] END)[1])[1]",
        max_v4
    )
}

/// Keep IPADDRESS distinct from VARCHAR until an explicit reader consumes it.
pub(crate) fn ip_text(node: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
    let Some(("function", payload)) = node_kind(node) else {
        return Ok(None);
    };
    let name = call_name(payload);
    if !matches!(
        name.as_str(),
        "TO_IPADDRESS" | "TRY_TO_IPADDRESS" | "IPADDRESS_TRUNC"
    ) || site.context.schema.functions.contains_key(&name)
        || site.context.options.overrides.contains_key(&name)
    {
        return Ok(None);
    }
    let _rule = site.context.log.rule(IP_TEXT);
    let construct = function_construct(&name);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["name", "args"], &construct)?;
    let invalid = || {
        outside_conditions(
            construct.clone(),
            "expected address text and an integer prefix for truncation".to_owned(),
        )
    };
    let (value, prefix) = match (name.as_str(), list(payload, "args")) {
        ("TO_IPADDRESS" | "TRY_TO_IPADDRESS", [value]) => (value, None),
        ("IPADDRESS_TRUNC", [address, length]) => {
            let Some(("cast", cast)) = node_kind(address) else {
                return Err(invalid());
            };
            if !matches!(
                cast.pointer("/to/name").and_then(Value::as_str),
                Some("IPADDRESS")
            ) || !matches!(
                cast.pointer("/to/data_type").and_then(Value::as_str),
                Some("custom")
            ) {
                return Err(invalid());
            }
            let cast = payload_object(cast, &construct)?;
            require_understood(cast, &["this", "to"], &construct)?;
            let length = convert_expression(length, site)?;
            if !matches!(length.data_type, SnowflakeType::Number { scale: 0, .. }) {
                return Err(invalid());
            }
            (field(cast, "this", &construct)?, Some(length.sql))
        }
        _ => return Err(invalid()),
    };
    let text = convert_expression(value, site)?;
    if text.data_type != SnowflakeType::Varchar {
        return Err(invalid());
    }
    Ok(Some(address_sql(
        &text.sql,
        prefix.as_deref(),
        matches!(name.as_str(), "TRY_TO_IPADDRESS"),
    )))
}
