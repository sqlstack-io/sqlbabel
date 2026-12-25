//! `parsed_ip`: PARSE_IP over text `input` as an OBJECT, unsigned 32-bit fields most significant first.

use sqlbabel_diagnostics::failures::constants::IP_PARSE_ERROR;
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;

use crate::addresses::_helpers::ipv4_pattern::ipv4_pattern;
use crate::addresses::_helpers::ipv6_text::ipv6_text;
use crate::addresses::_helpers::ipv6_words::ipv6_words;
use crate::raises::main::raised::raised;

/// PARSE_IP emits unsigned 32-bit fields, most significant first.
pub fn parsed_ip(input: &str, kind: &str, permissive: bool) -> String {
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
