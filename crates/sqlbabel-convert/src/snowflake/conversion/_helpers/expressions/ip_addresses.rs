//! Render addresses without requiring the DuckDB inet extension.

use crate::snowflake::conversion::_helpers::expressions::scalar::{call_name, convert_expression};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    field, function_construct, list, node_kind, payload_object, require_understood,
};
use crate::snowflake::conversion::constants::IP_TEXT;
use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::{
    INVALID_ARGUMENT_VALUE, INVALID_IP, IP_PARSE_ERROR,
};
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

fn ipv4_pattern() -> String {
    let octet = "(0|[1-9][0-9]?|1[0-9]{2}|2[0-4][0-9]|25[0-5])";
    format!("{octet}(\\.{octet}){{3}}")
}

fn address_sql(input: &str, prefix: Option<&str>, trying: bool, ordered: bool) -> String {
    let dotted = ipv4_pattern();
    let group = "[0-9a-f]{1,4}";
    let bad = if trying {
        "NULL".to_owned()
    } else {
        raised(&tagged_message(INVALID_IP, "Invalid IPADDRESS"))
    };
    let range = raised(&tagged_message(
        INVALID_ARGUMENT_VALUE,
        "Invalid IPADDRESS_TRUNC prefix",
    ));
    let mixed = raised("Mixed IPv6 and dotted text is outside the supported domain");
    let mask = |value: &str, bits| {
        let shift = format!("CAST(least({bits}, greatest(0, {bits} * i - p[2])) AS INTEGER)");
        format!("(({value} >> {shift}) << {shift})")
    };
    let (v4, v6) = if ordered {
        (
            "'4' || array_to_string(list_transform(string_split(s,'.'),lambda x: lpad(x,3,'0')), '')".to_owned(),
            format!("'6' || array_to_string(list_transform({},lambda x: lpad(x,4,'0')), '')", ipv6_words()),
        )
    } else {
        (
            format!(
                "array_to_string(list_transform(string_split(s,'.'), lambda x, i: {}), '.')",
                mask("CAST(x AS INTEGER)", 8)
            ),
            ipv6_text(&format!(
                "list_transform({}, lambda x, i: lower(hex({})))",
                ipv6_words(),
                mask("CAST('0x' || x AS INTEGER)", 16)
            )),
        )
    };
    let max_v4 = if prefix.is_some() { 32 } else { 128 };
    let prefix = prefix.unwrap_or("128");
    format!(
        "list_transform([row(lower({input}), {prefix})], lambda p: list_transform([p[1]], lambda s: CASE \
        WHEN s IS NULL OR p[2] IS NULL THEN NULL \
        WHEN regexp_full_match(s, '{dotted}') THEN CASE WHEN p[2] NOT BETWEEN 0 AND {} THEN {range} ELSE {v4} END \
        ELSE list_transform([regexp_replace(s, ':{dotted}$', ':0:0')], lambda h: CASE \
        WHEN regexp_full_match(h, '{group}(:{group}){{7}}') OR (regexp_full_match(h,'({group}(:{group})*)?::({group}(:{group})*)?') AND len(regexp_extract_all(h,'[0-9a-f]+')) < 8) \
        THEN CASE WHEN h <> s THEN {mixed} WHEN p[2] NOT BETWEEN 0 AND 128 THEN {range} ELSE {v6} END \
        ELSE {bad} END)[1] END)[1])[1]",
        max_v4
    )
}

/// Compare whole address tokens after masking both sides to the requested network.
pub(super) fn search_ip(input: &str, query: &str) -> Option<String> {
    use std::net::{IpAddr, Ipv4Addr};

    let (address, prefix) = match query.split_once('/') {
        Some((address, bits)) => {
            let Ok(bits) = bits.parse::<u8>() else {
                return None;
            };
            (address, Some(bits))
        }
        None => (query, None),
    };
    let address = if address.contains(':') {
        let Ok(ip) = address.parse() else { return None };
        IpAddr::V6(ip)
    } else {
        let mut parts = address.split('.');
        let mut octets = [0; 4];
        for octet in &mut octets {
            let part = parts.next()?;
            const OCTET_DIGITS: usize = 3;
            if part.len() > OCTET_DIGITS || !part.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let Ok(value) = part.parse() else { return None };
            *octet = value;
        }
        if parts.next().is_some() {
            return None;
        }
        IpAddr::V4(Ipv4Addr::from(octets))
    };
    let width = if address.is_ipv4() { 32 } else { 128 };
    let bits = prefix.unwrap_or(width);
    if bits > width || matches!(address, IpAddr::V6(ip) if ip.to_ipv4_mapped().is_some()) {
        return None;
    }
    let masked = |sql: &str| address_sql(sql, Some(&bits.to_string()), true, false);
    let target = masked(&format!("'{address}'"));
    let (family, candidate) = if address.is_ipv4() {
        (
            "regexp_full_match(token, '[0-9]{1,3}([.][0-9]{1,3}){3}')",
            masked("regexp_replace(token, '(^|[.])0{1,2}([0-9])', '\\1\\2', 'g')"),
        )
    } else {
        ("contains(token, ':')", masked("token"))
    };
    let outside =
        raised("SEARCH_IP requires space-separated tokens without mixed IPv6 and dotted text");
    Some(format!(
        "list_transform([{input}], lambda data: CASE WHEN data IS NULL THEN NULL \
        WHEN NOT regexp_full_match(data, '[A-Za-z0-9.: ]*') OR regexp_matches(data, ':[^ ]*[.]|[.][^ ]*:') THEN {outside} ELSE \
        list_contains(list_transform(list_filter(string_split(data, ' '), lambda token: {family}), lambda token: {candidate}), {target}) END)[1]"
    ))
}

/// PARSE_IP emits unsigned 32-bit fields, most significant first.
pub(super) fn parse_ip(input: &str, kind: &str, permissive: bool) -> String {
    let unsupported = raised("json_fidelity: unsupported PARSE_IP spelling");
    let invalid = |reason: &str| match permissive {
        true => format!("json_object('error','{reason}')"),
        false => raised(&tagged_message(
            IP_PARSE_ERROR,
            &format!("Error parsing IP: {reason}"),
        )),
    };
    let overflow = invalid("Invalid IPv4 address. One or more fields is higher than 255.");
    let bad_text = invalid("invalid decimal string with non-digital input");
    let common = format!(
        "'snowflake$type','ip_address','ip_type','{kind}','host',s,'netmask_prefix_length',p"
    );
    let v4 = format!("{common},'family',4,'ipv4',n,'ip_fields',[n,0,0,0]");
    let hex = format!(
        "array_to_string(list_transform({},lambda x: upper(lpad(x,4,'0'))),'')",
        ipv6_words()
    );
    let group = "[0-9a-f]{1,4}";
    format!(
        "list_transform([string_split({input},'/')], lambda a: list_transform([a[1]], lambda s: \
         list_transform([try_cast(a[2] AS INTEGER)], lambda p: CASE \
         WHEN s IS NULL THEN NULL \
         WHEN len(a)>2 OR (len(a)=2 AND NOT regexp_full_match(a[2],'0|[1-9]|[12][0-9]|3[0-2]')) THEN {unsupported} \
         WHEN regexp_full_match(s,'{}') THEN \
         list_transform([list_sum(list_transform(string_split(s,'.'), lambda x,i: CAST(x AS BIGINT) << (8*(4-i))))], lambda n: \
         list_transform([(n >> (32-p)) << (32-p)], lambda lo: CASE \
         WHEN '{kind}'='cidr' AND (p IS NULL OR n<>lo) THEN {unsupported} \
         WHEN p IS NULL THEN json_object({v4}) ELSE json_object({v4},'ipv4_range_start',lo,'ipv4_range_end',lo+ (1::BIGINT << (32-p))-1) END)[1])[1] \
         WHEN p IS NOT NULL THEN {unsupported} \
         WHEN regexp_full_match(s,'([1-9][0-9]{{0,2}}|0)(\\.([1-9][0-9]{{0,2}}|0)){{3}}') THEN {overflow} \
         WHEN regexp_full_match(s,'[A-Za-z]+( [A-Za-z]+)*') THEN {bad_text} \
         WHEN '{kind}'='inet' AND (regexp_full_match(s,'{group}(:{group}){{7}}') OR \
         (regexp_full_match(s,'({group}(:{group})*)?::({group}(:{group})*)?') AND len(regexp_extract_all(s,'[0-9a-f]+'))<8)) THEN \
         list_transform([{hex}],lambda h: CASE WHEN s <> {} THEN {unsupported} ELSE json_object({common},'family',6,'hex_ipv6',h, \
         'ip_fields',list_transform(range(1,33,8),lambda i: CAST('0x'||substr(h,i,8) AS BIGINT))) END)[1] \
         ELSE {unsupported} END)[1])[1])[1]",
        ipv4_pattern(),
        ipv6_text(&format!(
            "list_transform({},lambda x: lower(hex(CAST('0x'||x AS INTEGER))))",
            ipv6_words()
        ))
    )
}

pub(super) fn address_cast(node: &Value) -> Option<&Value> {
    let (value, target) = super::structured::plain_cast(node)?;
    let ("custom", "IPADDRESS") = (
        target.get("data_type")?.as_str()?,
        target.get("name")?.as_str()?,
    ) else {
        return None;
    };
    if let Some(text) = value.pointer("/literal/value").and_then(Value::as_str)
        && text.parse::<std::net::IpAddr>().is_err()
    {
        return None;
    }
    Some(value)
}

pub(super) fn cast_sql(value: &Value, ordered: bool, site: Site<'_>) -> Result<String, Refusal> {
    let _rule = site.context.log.rule(IP_TEXT);
    let text = convert_expression(value, site)?;
    if text.data_type != SnowflakeType::Varchar {
        return Err(outside_conditions(
            function_construct("TO_IPADDRESS"),
            "expected IP address text".to_owned(),
        ));
    }
    Ok(address_sql(&text.sql, None, false, ordered))
}

/// Keep IPADDRESS distinct from VARCHAR until an explicit reader consumes it.
pub(crate) fn ip_text(node: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
    if let Some(value) = address_cast(node) {
        return cast_sql(value, false, site).map(Some);
    }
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
        false,
    )))
}
