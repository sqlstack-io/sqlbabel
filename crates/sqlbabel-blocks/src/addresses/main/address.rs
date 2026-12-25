//! `address`: TO_IPADDRESS, its TRY form, IPADDRESS_TRUNC and the IPADDRESS sort key over text `input`.

use sqlbabel_diagnostics::failures::constants::{INVALID_ARGUMENT_VALUE, INVALID_IP};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;

use crate::addresses::_helpers::ipv4_pattern::ipv4_pattern;
use crate::addresses::_helpers::ipv6_text::ipv6_text;
use crate::addresses::_helpers::ipv6_words::ipv6_words;
use crate::raises::main::raised::raised;

/// Canonical address text masked to `prefix` bits, or with `ordered` a family-first sort key.
pub fn address(input: &str, prefix: Option<&str>, trying: bool, ordered: bool) -> String {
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
