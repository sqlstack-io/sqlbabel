//! The NET functions over IP addresses: IPv4 and IPv6 text read and written as BigQuery reads and writes them, integers, masks and prefixes, folded when their arguments are known.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{
    expression, int_constant, is_null,
};
use crate::bigquery::conversion::_helpers::expressions::literals::{bytes, text_value};
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::support::guards::{guarded, quoted_text, typed};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::outside_function;
use crate::bigquery::conversion::constants::NET_RULE;
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

const IP_FROM_STRING: &str = "NET.IP_FROM_STRING";
const SAFE_IP_FROM_STRING: &str = "NET.SAFE_IP_FROM_STRING";
const IP_TO_STRING: &str = "NET.IP_TO_STRING";
const IP_NET_MASK: &str = "NET.IP_NET_MASK";
const IP_TRUNC: &str = "NET.IP_TRUNC";
const IPV4_FROM_INT64: &str = "NET.IPV4_FROM_INT64";
const IPV4_TO_INT64: &str = "NET.IPV4_TO_INT64";
const HOST: &str = "NET.HOST";
/// Each function this file converts and the types of its arguments.
const NET_FUNCTIONS: [(&str, &[BigqueryType]); 8] = [
    (HOST, &[BigqueryType::String]),
    (IP_FROM_STRING, &[BigqueryType::String]),
    (SAFE_IP_FROM_STRING, &[BigqueryType::String]),
    (IP_TO_STRING, &[BigqueryType::Bytes]),
    (IP_NET_MASK, &[BigqueryType::Int64, BigqueryType::Int64]),
    (IP_TRUNC, &[BigqueryType::Bytes, BigqueryType::Int64]),
    (IPV4_FROM_INT64, &[BigqueryType::Int64]),
    (IPV4_TO_INT64, &[BigqueryType::Bytes]),
];
const UNPARSEABLE_ERROR: &str =
    "argument rejected: NET.IP_FROM_STRING() encountered an unparseable IP-address";
const ADDRESS_LENGTH_ERROR: &str =
    "argument rejected: NET function expected an IP address of 4 (for IPv4) or 16 (for IPv6) bytes";
const IPV4_LENGTH_ERROR: &str =
    "argument rejected: NET.IPV4_TO_INT64() encountered a non-IPv4 address";
const INTEGER_IP_ERROR: &str =
    "argument rejected: NET.IPV4_FROM_INT64() encountered an invalid integer IP";
const MASK_BYTES_ERROR: &str = "argument rejected: The first argument of NET.IP_NET_MASK() must be either 4 (for IPv4) or 16 (for IPv6)";
const PREFIX_ERROR: &str = "argument rejected: The prefix length of a NET function must be between 0 and 8 * the address length";
/// The lowest and highest INT64 NET.IPV4_FROM_INT64 reads, its low 32 bits as the address.
const LOWEST_INTEGER_IP: i64 = -0x8000_0000;
const HIGHEST_INTEGER_IP: i64 = 0xFFFF_FFFF;
const IPV4_BYTES: usize = 4;
const IPV6_BYTES: usize = 16;
const IPV6_GROUPS: usize = 8;
const GROUP_DIGITS: usize = 4;
const BITS_PER_BYTE: i64 = 8;
const MAX_OCTET: u32 = 255;
const OCTET_DIGITS: usize = 3;
/// A decimal octet of 0 to 255 without leading zeros, as RE2 reads it.
const OCTET: &str = "(25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9]?[0-9])";
/// One to four hexadecimal digits, as RE2 reads them.
const GROUP: &str = "[0-9a-fA-F]{1,4}";
/// The hexadecimal text of the twelve bytes before an IPv4 address mapped into IPv6, and of the twelve before one in IPv4-compatible form.
const MAPPED_PREFIX: &str = "00000000000000000000ffff";
const COMPATIBLE_PREFIX: &str = "000000000000000000000000";
/// The group index of the mapped prefix's `ffff`, and the first group of an embedded IPv4 address.
const MAPPED_GROUP: usize = 5;
const EMBEDDED_GROUP: usize = 6;
const MAPPED_WORD: u16 = 0xFFFF;
const MIN_RUN: usize = 2;
/// The whitespace BigQuery trims from a URL: ASCII's.
const URL_WHITESPACE: &[char] = &[' ', '\t', '\n', '\x0B', '\x0C', '\r'];
/// The characters that end a URL's network location, and those read as a slash.
const NETWORK_END: &[u8] = b"#/?\\";
const SLASHES: &[u8] = b"/\\";
const BRACKETS: &[u8] = b"[]";

/// `name(arguments)` for the NET functions this file converts; `None` for any other function.
pub(crate) fn net_call(
    name: &str,
    arguments: &[Value],
    safe: bool,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let (_, types) = NET_FUNCTIONS
        .iter()
        .find(|(function, _)| *function == name)?;
    let _rule = site.log.rule(NET_RULE);
    if safe {
        return Some(Err(outside_function(
            name,
            "BigQuery rejects the SAFE. prefix on a NET function".to_owned(),
        )));
    }
    Some(net_function(name, types, arguments, site))
}

fn net_function(
    name: &str,
    types: &[BigqueryType],
    arguments: &[Value],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if arguments.len() != types.len() {
        return Err(outside_function(
            name,
            format!("no rule converts {name} with {} arguments", arguments.len()),
        ));
    }
    let mut values: Vec<Emitted> = Vec::new();
    for (argument, expected) in arguments.iter().zip(types) {
        let value = expression(argument, site)?;
        if !matches!(value.data_type, BigqueryType::Null) && value.data_type != *expected {
            return Err(outside_function(
                name,
                format!(
                    "no rule converts {name} of a {} where it takes a {}",
                    value.data_type.name(),
                    expected.name()
                ),
            ));
        }
        values.push(value);
    }
    let result_type = match name {
        IP_TO_STRING | HOST => BigqueryType::String,
        IPV4_TO_INT64 => BigqueryType::Int64,
        _ => BigqueryType::Bytes,
    };
    if values.iter().any(is_null) {
        return Ok(null_of(result_type));
    }
    Ok(match (name, &values[..]) {
        (IP_FROM_STRING | SAFE_IP_FROM_STRING, [text]) => from_string(text, name == IP_FROM_STRING),
        (IP_TO_STRING, [address]) => to_string(address),
        (HOST, [url]) => host(url),
        (IP_NET_MASK, [length, prefix]) => net_mask(length, prefix),
        (IP_TRUNC, [address, prefix]) => truncated(address, prefix),
        (IPV4_FROM_INT64, [number]) => from_int(number),
        (_, [address]) => to_int(address),
        _ => typed(String::new(), result_type),
    })
}

/// A raising expression of `data_type`, BigQuery's error `message`.
fn raising(message: &str, data_type: BigqueryType) -> Emitted {
    guarded(
        vec![(Some(Vec::new()), message)],
        String::new(),
        data_type,
        false,
    )
}

/// The known BYTES of a value, `None` when not known.
fn known_bytes(value: &Emitted) -> Option<&[u8]> {
    match &value.constant {
        Some(Constant::Bytes(read)) => Some(read),
        _ => None,
    }
}

/// `NET.IP_FROM_STRING(text)`, or its SAFE_ form, which gives NULL where it raises.
fn from_string(text: &Emitted, raises: bool) -> Emitted {
    let failure = match raises {
        true => format!("error({})", quoted_text(UNPARSEABLE_ERROR)),
        false => "NULL".to_owned(),
    };
    if let Some(Constant::Text(known)) = &text.constant {
        return match (parsed(known), raises) {
            (Some(address), _) => bytes(address),
            (None, true) => raising(UNPARSEABLE_ERROR, BigqueryType::Bytes),
            (None, false) => null_of(BigqueryType::Bytes),
        };
    }
    let ipv4 = format!("{OCTET}(\\.{OCTET}){{3}}");
    let dotted = "unhex(array_to_string(list_transform(string_split(s, '.'), lambda o: lpad(to_hex(CAST(o AS INTEGER)), 2, '0')), ''))";
    let tail_words = "printf('%x:%x', CAST(q[1] AS INTEGER) * 256 + CAST(q[2] AS INTEGER), CAST(q[3] AS INTEGER) * 256 + CAST(q[4] AS INTEGER))";
    let sides = "string_split(h, '::')";
    let side = |index: u8| {
        format!(
            "CASE WHEN coalesce({sides}[{index}], '') = '' THEN []::VARCHAR[] ELSE string_split({sides}[{index}], ':') END"
        )
    };
    let (left, right) = (side(1), side(2));
    let groups = format!(
        "{left} || list_resize([]::VARCHAR[], {IPV6_GROUPS} - len({left}) - len({right}), '0') || {right}"
    );
    let ipv6 = format!(
        "list_transform([CASE WHEN t = '' THEN s WHEN ends_with(left(s, length(s) - length(t)), ':') THEN left(s, length(s) - length(t)) || list_transform([string_split(t, '.')], lambda q: {tail_words})[1] END], lambda h: CASE WHEN regexp_full_match(h, '{GROUP}(:{GROUP}){{7}}') OR (regexp_full_match(h, '({GROUP}(:{GROUP})*)?::({GROUP}(:{GROUP})*)?') AND len(regexp_extract_all(h, '[0-9a-fA-F]+')) < {IPV6_GROUPS}) THEN unhex(array_to_string(list_transform({groups}, lambda g: lpad(g, {GROUP_DIGITS}, '0')), '')) ELSE {failure} END)[1]"
    );
    typed(
        format!(
            "list_transform([{}], lambda s: CASE WHEN s IS NULL THEN NULL WHEN regexp_full_match(s, '{ipv4}') THEN {dotted} ELSE list_transform([regexp_extract(s, '{ipv4}$')], lambda t: {ipv6})[1] END)[1]",
            text.sql
        ),
        BigqueryType::Bytes,
    )
}

/// `NET.IP_TO_STRING(address)`: dotted IPv4, or IPv6 as glibc writes it, the longest run of two or more zero groups compressed and IPv4 kept in its mapped and compatible forms.
fn to_string(address: &Emitted) -> Emitted {
    if let Some(known) = known_bytes(address) {
        return match written(known) {
            Some(text) => text_value(&text),
            None => raising(ADDRESS_LENGTH_ERROR, BigqueryType::String),
        };
    }
    let dotted = |offset: usize| {
        format!(
            "array_to_string(list_transform(range(4), lambda i: CAST('0x' || substr(h, {offset} + 2 * i + 1, 2) AS INTEGER)), '.')"
        )
    };
    let embedded = dotted(2 * IPV4_BYTES * 3);
    let words = "':' || array_to_string(list_transform(regexp_extract_all(h, '.{4}'), lambda g: coalesce(nullif(ltrim(g, '0'), ''), '0')), ':') || ':'";
    let compressed = "regexp_replace(regexp_replace(CASE WHEN r IS NULL THEN w ELSE regexp_replace(w, ':' || repeat('0:', r), '::') END, '^:([^:])', '\\1'), '([^:]):$', '\\1')";
    let ipv6 = format!(
        "list_transform([{words}], lambda w: list_transform([list_max(list_filter(range({MIN_RUN}, {}), lambda l: contains(w, ':' || repeat('0:', l))))], lambda r: {compressed})[1])[1]",
        IPV6_GROUPS + 1
    );
    typed(
        format!(
            "list_transform([lower(hex({}))], lambda h: CASE WHEN h IS NULL THEN NULL WHEN length(h) = {} THEN {} WHEN length(h) = {} THEN CASE WHEN starts_with(h, '{MAPPED_PREFIX}') THEN '::ffff:' || {embedded} WHEN starts_with(h, '{COMPATIBLE_PREFIX}') AND substr(h, 25, 4) <> '0000' THEN '::' || {embedded} ELSE {ipv6} END ELSE error({}) END)[1]",
            address.sql,
            2 * IPV4_BYTES,
            dotted(0),
            2 * IPV6_BYTES,
            quoted_text(ADDRESS_LENGTH_ERROR)
        ),
        BigqueryType::String,
    )
}

/// The prefix-length check of a NET function, `None` when a known prefix and length need none, `Some([])` when they surely fail.
fn prefix_check(prefix: &Emitted, bits: (&str, Option<i64>)) -> Option<Vec<String>> {
    match (int_constant(prefix), bits.1) {
        (Some(known), Some(most)) => (!(0..=most).contains(&known)).then(Vec::new),
        _ => Some(vec![format!(
            "NOT ({} BETWEEN 0 AND {})",
            prefix.sql, bits.0
        )]),
    }
}

/// The mask of `prefix` leading one bits in `bits` bits, as BYTES.
fn mask(prefix: &str, bits: &str) -> String {
    format!("CAST(CAST(rpad(repeat('1', {prefix}), CAST({bits} AS INTEGER), '0') AS BIT) AS BLOB)")
}

/// `NET.IP_NET_MASK(length, prefix)`: `length` bytes whose first `prefix` bits are one.
fn net_mask(length: &Emitted, prefix: &Emitted) -> Emitted {
    let known_length = int_constant(length);
    if let (Some(count), Some(ones)) = (known_length, int_constant(prefix)) {
        return match usize::try_from(count) {
            Ok(IPV4_BYTES | IPV6_BYTES) if (0..=count * BITS_PER_BYTE).contains(&ones) => {
                bytes(masked(&vec![0xFF; count as usize], ones))
            }
            Ok(IPV4_BYTES | IPV6_BYTES) => raising(PREFIX_ERROR, BigqueryType::Bytes),
            _ => raising(MASK_BYTES_ERROR, BigqueryType::Bytes),
        };
    }
    let length_check = match known_length {
        Some(4 | 16) => None,
        Some(_) => Some(Vec::new()),
        None => Some(vec![format!("{} NOT IN (4, 16)", length.sql)]),
    };
    let bits = format!("{} * {BITS_PER_BYTE}", length.sql);
    let most = known_length.map(|count| count * BITS_PER_BYTE);
    guarded(
        vec![
            (length_check, MASK_BYTES_ERROR),
            (prefix_check(prefix, (&bits, most)), PREFIX_ERROR),
        ],
        mask(&prefix.sql, &bits),
        BigqueryType::Bytes,
        false,
    )
}

/// `bytes` with every bit after the first `prefix` cleared.
fn masked(address: &[u8], prefix: i64) -> Vec<u8> {
    address
        .iter()
        .enumerate()
        .map(|(index, byte)| {
            let kept = (prefix - BITS_PER_BYTE * index as i64).clamp(0, BITS_PER_BYTE);
            match kept {
                0 => 0,
                kept => byte & (0xFF_u8 << (BITS_PER_BYTE - kept)),
            }
        })
        .collect()
}

/// `NET.IP_TRUNC(address, prefix)`: the address with every bit after the first `prefix` cleared.
fn truncated(address: &Emitted, prefix: &Emitted) -> Emitted {
    let known_length = known_bytes(address).map(<[u8]>::len);
    if let (Some(read), Some(ones)) = (known_bytes(address), int_constant(prefix)) {
        return match read.len() {
            IPV4_BYTES | IPV6_BYTES if (0..=BITS_PER_BYTE * read.len() as i64).contains(&ones) => {
                bytes(masked(read, ones))
            }
            IPV4_BYTES | IPV6_BYTES => raising(PREFIX_ERROR, BigqueryType::Bytes),
            _ => raising(ADDRESS_LENGTH_ERROR, BigqueryType::Bytes),
        };
    }
    let length_check = match known_length {
        Some(IPV4_BYTES | IPV6_BYTES) => None,
        Some(_) => Some(Vec::new()),
        None => Some(vec![format!(
            "octet_length({}) NOT IN (4, 16)",
            address.sql
        )]),
    };
    let bits = format!("octet_length({}) * {BITS_PER_BYTE}", address.sql);
    let most = known_length.map(|count| count as i64 * BITS_PER_BYTE);
    guarded(
        vec![
            (length_check, ADDRESS_LENGTH_ERROR),
            (prefix_check(prefix, (&bits, most)), PREFIX_ERROR),
        ],
        format!(
            "CAST(CAST({} AS BIT) & CAST(rpad(repeat('1', {}), CAST({bits} AS INTEGER), '0') AS BIT) AS BLOB)",
            address.sql, prefix.sql
        ),
        BigqueryType::Bytes,
        false,
    )
}

/// `NET.IPV4_FROM_INT64(number)`: the low 32 bits of a number from -2^31 to 2^32 - 1, big-endian.
fn from_int(number: &Emitted) -> Emitted {
    if let Some(known) = int_constant(number) {
        return match (LOWEST_INTEGER_IP..=HIGHEST_INTEGER_IP).contains(&known) {
            true => bytes((known as u32).to_be_bytes().to_vec()),
            false => raising(INTEGER_IP_ERROR, BigqueryType::Bytes),
        };
    }
    guarded(
        vec![(
            Some(vec![format!(
                "NOT ({} BETWEEN {LOWEST_INTEGER_IP} AND {HIGHEST_INTEGER_IP})",
                number.sql
            )]),
            INTEGER_IP_ERROR,
        )],
        format!(
            "unhex(lpad(to_hex({} & {HIGHEST_INTEGER_IP}), 8, '0'))",
            number.sql
        ),
        BigqueryType::Bytes,
        false,
    )
}

/// `NET.IPV4_TO_INT64(address)`: four bytes as an unsigned big-endian number.
fn to_int(address: &Emitted) -> Emitted {
    if let Some(known) = known_bytes(address) {
        return match <[u8; IPV4_BYTES]>::try_from(known) {
            Ok(four) => Emitted {
                sql: u32::from_be_bytes(four).to_string(),
                data_type: BigqueryType::Int64,
                constant: Some(Constant::Int(i64::from(u32::from_be_bytes(four)))),
            },
            Err(_) => raising(IPV4_LENGTH_ERROR, BigqueryType::Int64),
        };
    }
    guarded(
        vec![(
            Some(vec![format!("octet_length({}) <> 4", address.sql)]),
            IPV4_LENGTH_ERROR,
        )],
        format!("CAST('0x' || hex({}) AS BIGINT)", address.sql),
        BigqueryType::Int64,
        false,
    )
}

/// `NET.HOST(url)` as ZetaSQL takes it: after an optional `scheme://` or `//` and the last `@`, up to `#`, `/`, `?`, `\\` or a port's `:`, a bracketed IPv6 address kept whole, leading dots dropped and trailing ones kept as one; NULL when empty.
fn host(url: &Emitted) -> Emitted {
    if let Some(Constant::Text(known)) = &url.constant {
        return match host_of(known) {
            Some(text) => text_value(&text),
            None => null_of(BigqueryType::String),
        };
    }
    let trimmed = format!(
        "trim({}, ' \t\n' || chr(11) || chr(12) || chr(13))",
        url.sql
    );
    let location = format!(
        "regexp_extract(regexp_extract({trimmed}, '^(?:[/\\\\]{{2}}|[^#/?\\\\:]*:[/\\\\]{{2}})?([^#/?\\\\]*)', 1), '[^@]*$')"
    );
    let name = format!("regexp_extract({location}, '^(\\[[^\\[\\]]*[\\[\\]]?)?[^:]*')");
    typed(
        format!("nullif(regexp_replace(ltrim({name}, '.'), '\\.+$', '.'), '')"),
        BigqueryType::String,
    )
}

/// The host ZetaSQL's `NET.HOST` takes from a URL, `None` when empty.
fn host_of(url: &str) -> Option<String> {
    let url = url.trim_matches(URL_WHITESPACE).as_bytes();
    let slash = |index: usize| url.get(index).is_some_and(|byte| SLASHES.contains(byte));
    let (mut begin, mut end, mut scheme_open) = (0, url.len(), true);
    if slash(0) && slash(1) {
        (begin, scheme_open) = (2, false);
    }
    let mut index = begin;
    while index < end {
        let byte = url[index];
        if NETWORK_END.contains(&byte) {
            end = index;
            break;
        }
        if byte == b':' && scheme_open {
            if index + 2 < url.len() && slash(index + 1) && slash(index + 2) {
                index += 2;
                begin = index + 1;
            }
            scheme_open = false;
        } else if byte == b'@' {
            begin = index + 1;
        }
        index += 1;
    }
    let mut cut = begin;
    if url.get(begin) == Some(&b'[') {
        cut += 1;
        while cut < end && !BRACKETS.contains(&url[cut]) {
            cut += 1;
        }
        cut = (cut + 1).min(end);
    }
    if let Some(colon) = url[cut..end].iter().position(|byte| *byte == b':') {
        end = cut + colon;
    }
    while begin < end && url[begin] == b'.' {
        begin += 1;
    }
    if end > begin && url[end - 1] == b'.' {
        while url[end - 2] == b'.' {
            end -= 1;
        }
    }
    let host = String::from_utf8_lossy(&url[begin..end]).into_owned();
    (!host.is_empty()).then_some(host)
}

/// An IPv4 address as BigQuery reads one: four decimal octets of at most 255, none with a leading zero.
fn ipv4(text: &str) -> Option<[u8; IPV4_BYTES]> {
    let octets: Vec<&str> = text.split('.').collect();
    let mut address = [0; IPV4_BYTES];
    if octets.len() != IPV4_BYTES {
        return None;
    }
    for (slot, octet) in address.iter_mut().zip(octets) {
        let digits = !octet.is_empty()
            && octet.len() <= OCTET_DIGITS
            && octet.bytes().all(|byte| byte.is_ascii_digit())
            && (octet.len() == 1 || !octet.starts_with('0'));
        let value = octet.parse::<u32>().unwrap_or(u32::MAX);
        if !digits || value > MAX_OCTET {
            return None;
        }
        *slot = value as u8;
    }
    Some(address)
}

/// The groups of one side of `::`, each one to four hexadecimal digits; none for an empty side.
fn hex_groups(side: &str) -> Option<Vec<u16>> {
    if side.is_empty() {
        return Some(Vec::new());
    }
    side.split(':').map(hex_group).collect()
}

/// One to four hexadecimal digits as a group's number.
fn hex_group(group: &str) -> Option<u16> {
    let digits = !group.is_empty()
        && group.len() <= GROUP_DIGITS
        && group.bytes().all(|byte| byte.is_ascii_hexdigit());
    match (digits, u16::from_str_radix(group, 16)) {
        (true, Ok(word)) => Some(word),
        _ => None,
    }
}

/// An address as BigQuery reads its text: IPv4 as four bytes, IPv6 as sixteen, `None` for any other text. An IPv6 address ending in IPv4 reads that IPv4 as two groups.
fn parsed(text: &str) -> Option<Vec<u8>> {
    if let Some(address) = ipv4(text) {
        return Some(address.to_vec());
    }
    let groups = match text.rsplit_once(':') {
        Some((head, tail)) if tail.contains('.') => {
            let [a, b, c, d] = ipv4(tail)?;
            format!(
                "{head}:{:x}:{:x}",
                u16::from_be_bytes([a, b]),
                u16::from_be_bytes([c, d])
            )
        }
        _ => text.to_owned(),
    };
    let words = match groups.split_once("::") {
        Some((left, right)) => {
            let (mut words, right) = (hex_groups(left)?, hex_groups(right)?);
            if words.len() + right.len() >= IPV6_GROUPS {
                return None;
            }
            words.resize(IPV6_GROUPS - right.len(), 0);
            words.extend(right);
            words
        }
        None => hex_groups(&groups)?,
    };
    (words.len() == IPV6_GROUPS).then(|| words.iter().flat_map(|word| word.to_be_bytes()).collect())
}

/// An address's text as BigQuery writes it, `None` for any length but 4 and 16.
fn written(address: &[u8]) -> Option<String> {
    let dotted = |four: &[u8]| four.iter().map(u8::to_string).collect::<Vec<_>>().join(".");
    match address.len() {
        IPV4_BYTES => return Some(dotted(address)),
        IPV6_BYTES => {}
        _ => return None,
    }
    let words: Vec<u16> = address
        .chunks(2)
        .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
        .collect();
    let leading_zeros = words.iter().take_while(|word| **word == 0).count();
    let embedded = dotted(&address[2 * EMBEDDED_GROUP..]);
    if leading_zeros == EMBEDDED_GROUP {
        return Some(format!("::{embedded}"));
    }
    if leading_zeros == MAPPED_GROUP && words[MAPPED_GROUP] == MAPPED_WORD {
        return Some(format!("::ffff:{embedded}"));
    }
    let (mut best, mut run) = ((0, 0), (0, 0));
    for (index, word) in words.iter().enumerate() {
        run = match (*word, run) {
            (0, (start, length)) if length > 0 => (start, length + 1),
            (0, _) => (index, 1),
            _ => (0, 0),
        };
        if run.1 > best.1 {
            best = run;
        }
    }
    let texts: Vec<String> = words.iter().map(|word| format!("{word:x}")).collect();
    Some(match best {
        (start, length) if length >= MIN_RUN => format!(
            "{}::{}",
            texts[..start].join(":"),
            texts[start + length..].join(":")
        ),
        _ => texts.join(":"),
    })
}
