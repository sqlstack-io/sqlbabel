//! Render addresses without requiring the DuckDB inet extension.

use crate::snowflake::conversion::_helpers::expressions::scalar::{call_name, convert_expression};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    field, function_construct, list, node_kind, payload_object, require_understood,
};
use crate::snowflake::conversion::constants::IP_TEXT;
use serde_json::Value;
use sqlbabel_blocks::addresses::main::address::address as address_sql;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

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
