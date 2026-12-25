//! IPADDRESS text, sort keys and truncation of closed literals, computed as the reader's formula does.

use serde_json::Value;
use sqlbabel_blocks::addresses::main::address::address;
use sqlbabel_blocks::addresses::main::parsed_ip::parsed_ip;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::json_kinds::guard_tag;
use crate::duckdb::conversion::_helpers::databricks::moments::formula;
use crate::duckdb::conversion::_helpers::databricks::spatial::{invalid, normalized};
use crate::duckdb::conversion::_helpers::databricks::spatial_cells::unify;
use crate::duckdb::conversion::_helpers::databricks::spatial_text::tagged;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

/// The placeholders the reader's formula is matched against: the address text and the prefix.
const SLOTS: [&str; 2] = ["ip_input", "ip_prefix"];
/// Each address a wrapping expression reads, bound as a Databricks lambda parameter.
const VALUE: &str = "ip_value";
const MIXED: &str = "Mixed IPv6 and dotted text is outside the supported domain";
const BAD: &str = ": Invalid IPADDRESS";
const RANGE: &str = ": Invalid IPADDRESS_TRUNC prefix";
const DEFAULT_PREFIX: i64 = 128;
const V4_PREFIX: i64 = 32;
const OCTET_BITS: i64 = 8;
const WORD_BITS: i64 = 16;
const WORDS: usize = 8;
const OCTETS: usize = 4;
const OCTET_DIGITS: usize = 3;
const GROUP_DIGITS: usize = 4;
const MAX_OCTET: i64 = 255;
/// What every PARSE_IP formula raises for a spelling outside the supported domain.
const UNSUPPORTED: &str = ": unsupported PARSE_IP spelling";
/// What a PARSE_IP of an octet past 255 reports.
const OVERFLOW: &str = "Invalid IPv4 address. One or more fields is higher than 255.";
/// What a PARSE_IP of words reports.
const BAD_TEXT: &str = "invalid decimal string with non-digital input";
/// The prefix a CIDR or IPv4 PARSE_IP reads most.
const PARSE_PREFIX: i64 = 32;
/// The most digits a PARSE_IP prefix has.
const PREFIX_DIGITS: usize = 2;
/// The base a prefix's digits are read in.
const DECIMAL_BASE: i64 = 10;
/// The hex digits of each of the four IPv6 fields PARSE_IP reports.
const FIELD_DIGITS: usize = 8;

/// What the reader gives for one address and prefix.
enum Outcome {
    Text(String),
    Null,
    Raise(String),
}

/// One reader formula: whether it tolerates bad text, gives a sort key, or reads a prefix.
#[derive(Clone, Copy)]
struct Form {
    trying: bool,
    ordered: bool,
    truncated: bool,
}

/// The messages one site raises, as tagged in its own formula.
struct Messages {
    bad: Option<String>,
    range: Option<String>,
}

fn template(form: Form) -> Result<Value, Refusal> {
    let [text, prefix] = SLOTS;
    let sql = address(
        text,
        form.truncated.then_some(prefix),
        form.trying,
        form.ordered,
    );
    formula(&untagged(&sql))
}

/// The reader tags each error site after building it; match any tag.
pub(super) fn untagged(sql: &str) -> String {
    let mut out = String::new();
    let mut rest = sql;
    while let Some(i) = rest.find("sqlbabel:") {
        let (head, tail) = rest.split_at(i + "sqlbabel:".len());
        out.push_str(head);
        let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        out.push_str(&tail[..digits]);
        if tail[digits..].starts_with(": ") {
            out.push_str("#?");
        }
        rest = &tail[digits..];
    }
    out.push_str(rest);
    out
}

/// A site: its JSON pointer, its form and the operands bound to each slot.
type Site = (String, Form, Vec<Option<Value>>);

/// Every reader address site in `tree`, outermost first, with its form and bound operands.
fn sites((tree, path): (&Value, &str), forms: &[(Form, Value)], slots: &[Value]) -> Vec<Site> {
    for (form, template) in forms {
        if let Some(bound) = unify((template, tree), slots, vec![None; slots.len()]) {
            return vec![(path.to_owned(), *form, bound)];
        }
    }
    let mut found: Vec<Site> = Vec::new();
    match tree {
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                found.extend(sites((item, &format!("{path}/{i}")), forms, slots));
            }
        }
        Value::Object(fields) => {
            for (key, value) in fields {
                found.extend(sites((value, &format!("{path}/{key}")), forms, slots));
            }
        }
        _ => {}
    }
    found
}

/// Dotted IPv4 text with octets in range and without leading zeros.
fn dotted(s: &str) -> Option<Vec<i64>> {
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != OCTETS {
        return None;
    }
    let mut octets: Vec<i64> = Vec::with_capacity(OCTETS);
    for part in parts {
        let digits = !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit());
        if !digits || part.len() > OCTET_DIGITS || (part.len() > 1 && part.starts_with('0')) {
            return None;
        }
        let Ok(value) = part.parse::<i64>() else {
            return None;
        };
        if value > MAX_OCTET {
            return None;
        }
        octets.push(value);
    }
    Some(octets)
}

fn hex_digit(c: u8) -> bool {
    c.is_ascii_digit() || (b'a'..=b'f').contains(&c)
}

fn group(g: &str) -> bool {
    (1..=GROUP_DIGITS).contains(&g.len()) && g.bytes().all(hex_digit)
}

fn groups(side: &str) -> bool {
    side.split(':').all(group)
}

/// Eight colon-separated groups, or one `::` with fewer than eight groups around it.
fn ipv6(h: &str) -> bool {
    let full = h.split(':').count() == WORDS && groups(h);
    let compressed = match h.split_once("::") {
        Some((l, r)) if !r.contains("::") => {
            (l.is_empty() || groups(l))
                && (r.is_empty() || groups(r))
                && h.split(':').filter(|g| !g.is_empty()).count() < WORDS
        }
        _ => false,
    };
    full || compressed
}

/// The eight words of IPv6 text, expanding a single `::`.
fn words(s: &str) -> Vec<String> {
    let mut parts = s.split("::");
    let side = |p: Option<&str>| -> Vec<String> {
        match p {
            Some(p) if !p.is_empty() => p.split(':').map(str::to_owned).collect(),
            _ => Vec::new(),
        }
    };
    let (left, right) = (side(parts.next()), side(parts.next()));
    let zeros = WORDS.saturating_sub(left.len() + right.len());
    left.into_iter()
        .chain(std::iter::repeat_n("0".to_owned(), zeros))
        .chain(right)
        .collect()
}

/// Compress only the first longest zero run, never a single zero.
fn compressed(words: &[String]) -> String {
    let mut w = format!(":{}:", words.join(":"));
    if let Some(r) = (2..=WORDS)
        .rev()
        .find(|n| w.contains(&format!(":{}", "0:".repeat(*n))))
    {
        w = w.replacen(&format!(":{}", "0:".repeat(r)), "::", 1);
    }
    if w.len() > 1 && w.starts_with(':') && !w[1..].starts_with(':') {
        w.remove(0);
    }
    if w.len() > 1 && w.ends_with(':') && !w[..w.len() - 1].ends_with(':') {
        w.pop();
    }
    w
}

fn masked(value: i64, bits: i64, index: i64, prefix: i64) -> i64 {
    let shift = bits.min(0.max(bits * index - prefix));
    (value >> shift) << shift
}

/// The reader's address formula over one text and prefix.
fn outcome(raw: &str, prefix: i64, form: Form, messages: &Messages) -> Result<Outcome, Refusal> {
    let raise = |m: &Option<String>| m.clone().map(Outcome::Raise).ok_or_else(invalid);
    let s = raw.to_lowercase();
    let max_v4 = if form.truncated {
        V4_PREFIX
    } else {
        DEFAULT_PREFIX
    };
    if let Some(octets) = dotted(&s) {
        if !(0..=max_v4).contains(&prefix) {
            return raise(&messages.range);
        }
        if form.ordered {
            let key: String = s.split('.').map(|o| format!("{o:0>3}")).collect();
            return Ok(Outcome::Text(format!("4{key}")));
        }
        let text: Vec<String> = octets
            .iter()
            .zip(1..)
            .map(|(o, i)| masked(*o, OCTET_BITS, i, prefix).to_string())
            .collect();
        return Ok(Outcome::Text(text.join(".")));
    }
    let h = match s.rfind(':') {
        Some(i) if dotted(&s[i + 1..]).is_some() => format!("{}:0:0", &s[..i]),
        _ => s.clone(),
    };
    if !ipv6(&h) {
        return if form.trying {
            Ok(Outcome::Null)
        } else {
            raise(&messages.bad)
        };
    }
    if h != s {
        return Ok(Outcome::Raise(MIXED.to_owned()));
    }
    if !(0..=DEFAULT_PREFIX).contains(&prefix) {
        return raise(&messages.range);
    }
    let words = words(&s);
    if form.ordered {
        let key: String = words.iter().map(|w| format!("{w:0>4}")).collect();
        return Ok(Outcome::Text(format!("6{key}")));
    }
    let hex = words
        .iter()
        .zip(1..)
        .map(|(w, i)| {
            let value = i64::from_str_radix(w, 16).map_err(|_| invalid())?;
            Ok(format!("{:x}", masked(value, WORD_BITS, i, prefix)))
        })
        .collect::<Result<Vec<_>, Refusal>>()?;
    Ok(Outcome::Text(compressed(&hex)))
}

fn rendered(o: Outcome) -> String {
    match o {
        Outcome::Text(t) => string_literal(&t),
        Outcome::Null => "CAST(NULL AS STRING)".to_owned(),
        Outcome::Raise(m) => format!("CAST(RAISE_ERROR({}) AS STRING)", string_literal(&m)),
    }
}

/// One operand's closed values: a literal, or a column with its literals.
enum Operand {
    Literal(Option<String>),
    Column(String, Vec<Option<String>>),
}

fn operand(node: &Value, input: &DatabricksInput, text: bool) -> Result<Operand, Refusal> {
    if let Some(value) = node.pointer("/literal/value") {
        return Ok(Operand::Literal(value.as_str().map(str::to_owned)));
    }
    let column = node.get("column").ok_or_else(invalid)?;
    let (key, ty) = bound_column(column, input)?;
    let values = if text {
        if ty != DuckdbType::Varchar {
            return Err(invalid());
        }
        let (_, values) = input
            .text_values
            .iter()
            .find(|(k, _)| k == &key)
            .ok_or_else(invalid)?;
        values.iter().cloned().map(Some).collect()
    } else {
        let (_, values) = input
            .numeric_values
            .iter()
            .chain(&input.cast_values)
            .find(|(k, _)| k == &key)
            .ok_or_else(invalid)?;
        values
            .iter()
            .map(|v| v.as_ref().map(f64::to_string))
            .collect()
    };
    Ok(Operand::Column(key, values))
}

/// A whole prefix, as a closed numeric column or literal spells it.
fn integer(text: &str) -> Result<i64, Refusal> {
    let Ok(value) = text.parse::<i64>() else {
        return Err(invalid());
    };
    Ok(value)
}

/// The SQL of one site: a lookup over each literal of its address, and of its prefix when read.
fn site_sql(
    form: Form,
    (text, prefix): (&Operand, Option<&Operand>),
    messages: &Messages,
) -> Result<String, Refusal> {
    let case = |p: Option<i64>| -> Result<String, Refusal> {
        let p = p.unwrap_or(DEFAULT_PREFIX);
        match text {
            Operand::Literal(None) => Ok("CAST(NULL AS STRING)".to_owned()),
            Operand::Literal(Some(v)) => Ok(rendered(outcome(v, p, form, messages)?)),
            Operand::Column(key, values) => {
                let mut distinct: Vec<&String> = values.iter().flatten().collect();
                distinct.sort_unstable();
                distinct.dedup();
                if distinct.is_empty() {
                    return Ok("CAST(NULL AS STRING)".to_owned());
                }
                let mut sql = format!("CASE `{key}`");
                for v in distinct {
                    let value = rendered(outcome(v, p, form, messages)?);
                    sql.push_str(&format!(" WHEN {} THEN {value}", string_literal(v)));
                }
                Ok(format!(
                    "CASE WHEN `{key}` IS NULL THEN CAST(NULL AS STRING) ELSE {sql} END END"
                ))
            }
        }
    };
    match prefix {
        None => case(None),
        Some(Operand::Literal(None)) => Ok("CAST(NULL AS STRING)".to_owned()),
        Some(Operand::Literal(Some(p))) => case(Some(integer(p)?)),
        Some(Operand::Column(key, values)) => {
            let mut distinct: Vec<i64> = Vec::new();
            for value in values.iter().flatten() {
                distinct.push(integer(value)?);
            }
            distinct.sort_unstable();
            distinct.dedup();
            if distinct.is_empty() {
                return Ok("CAST(NULL AS STRING)".to_owned());
            }
            let mut sql =
                format!("CASE WHEN `{key}` IS NULL THEN CAST(NULL AS STRING) ELSE CASE `{key}`");
            for p in distinct {
                sql.push_str(&format!(" WHEN {p} THEN {}", case(Some(p))?));
            }
            sql.push_str(" END END");
            Ok(sql)
        }
    }
}

/// Reads each IPADDRESS formula of closed literals, inside whatever reads the addresses.
pub(super) fn ip_address(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    if !node.to_string().contains(MIXED) {
        return Ok(None);
    }
    let mut forms: Vec<(Form, Value)> = Vec::new();
    for (trying, ordered, truncated) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let form = Form {
            trying,
            ordered,
            truncated,
        };
        forms.push((form, template(form)?));
    }
    let slots: Vec<Value> = SLOTS
        .map(formula)
        .into_iter()
        .collect::<Result<Vec<Value>, Refusal>>()?;
    let tree = normalized(node);
    let found: Vec<Site> = sites((&tree, ""), &forms, &slots);
    if found.is_empty() {
        return Ok(None);
    }
    let mut values: Vec<String> = Vec::new();
    for (path, form, bound) in &found {
        let original = node.pointer(path).ok_or_else(invalid)?;
        let messages = Messages {
            bad: tagged(original, BAD),
            range: tagged(original, RANGE),
        };
        let text = operand(bound[0].as_ref().ok_or_else(invalid)?, input, true)?;
        let prefix = match &bound[1] {
            Some(p) => Some(operand(p, input, false)?),
            None => None,
        };
        values.push(site_sql(*form, (&text, prefix.as_ref()), &messages)?);
    }
    if let [(path, _, _)] = found.as_slice()
        && path.is_empty()
    {
        return Ok(Some((values.remove(0), DuckdbType::Varchar)));
    }
    let mut outer = tree.clone();
    let mut local = input.clone();
    for (i, (path, ..)) in found.iter().enumerate() {
        let name = format!("{VALUE}_{i}");
        *outer.pointer_mut(path).ok_or_else(invalid)? = formula(&name)?;
        local.columns.push((name, DuckdbType::Varchar));
    }
    let (mut sql, read) = expression(&outer, &local, log)?;
    for (i, value) in values.iter().enumerate().rev() {
        sql = format!("TRANSFORM(ARRAY({value}), {VALUE}_{i} -> {sql})[0]");
    }
    Ok(Some((sql, read)))
}

/// One PARSE_IP formula: its type name, whether it is CIDR, whether bad text gives an error object, and the address it reads.
struct Parse {
    kind: &'static str,
    cidr: bool,
    permissive: bool,
    text: Value,
}

/// Tag every site of `tree` with `#?`, as the reader's untagged formula spells them.
pub(super) fn wildcard(tree: &Value) -> Value {
    let mut tree = normalized(tree);
    let mut stack = vec![&mut tree];
    while let Some(value) = stack.pop() {
        match value {
            Value::Array(items) => stack.extend(items),
            Value::Object(fields) => stack.extend(fields.values_mut()),
            Value::String(s) if s.starts_with("json_fidelity#") => {
                if let Some(tag) = guard_tag(&Value::String(s.clone())) {
                    *s = s.replace(&format!("#{tag}:"), "#?:");
                }
            }
            _ => {}
        }
    }
    tree
}

/// The reader's PARSE_IP formula `node` is, if it is one.
fn parse(node: &Value) -> Result<Option<Parse>, Refusal> {
    if !node.to_string().contains(UNSUPPORTED) {
        return Ok(None);
    }
    let tree = wildcard(node);
    let slot = formula(SLOTS[0])?;
    for (kind, cidr) in [("inet", false), ("cidr", true)] {
        for permissive in [false, true] {
            let sql = untagged(&parsed_ip(SLOTS[0], kind, permissive))
                .replace("json_fidelity: ", "json_fidelity#?: ");
            if let Some(bound) = unify((&formula(&sql)?, &tree), &[slot.clone()], vec![None])
                && let [Some(text)] = bound.as_slice()
            {
                return Ok(Some(Parse {
                    kind,
                    cidr,
                    permissive,
                    text: text.clone(),
                }));
            }
        }
    }
    Ok(None)
}

/// Whether `node` is a reader PARSE_IP formula, whose object this writer spells as the VARIANT output wrapper writes it.
pub(super) fn parsed_object(node: &Value) -> Result<bool, Refusal> {
    Ok(parse(node)?.is_some())
}

/// The message of the raise in `node` that ends with `suffix`.
pub(super) fn raise_of(node: &Value, suffix: &str) -> Option<String> {
    match node {
        Value::Array(items) => items.iter().find_map(|x| raise_of(x, suffix)),
        Value::Object(fields) => fields.values().find_map(|x| raise_of(x, suffix)),
        Value::String(s) if s.ends_with(suffix) && s.contains('#') => Some(s.clone()),
        _ => None,
    }
}

/// Digits without a sign or leading zeros, at most `width` of them.
fn plain_digits(p: &str, width: usize) -> bool {
    let digits = !p.is_empty() && p.len() <= width && p.bytes().all(|c| c.is_ascii_digit());
    digits && (p.len() == 1 || !p.starts_with('0'))
}

/// Dotted text of four numbers without leading zeros, whatever their size.
fn dotted_digits(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == OCTETS && parts.iter().all(|p| plain_digits(p, OCTET_DIGITS))
}

/// A PARSE_IP prefix spelled without a sign or leading zeros, from 0 to 32.
fn prefix_digits(p: &str) -> Option<i64> {
    if !plain_digits(p, PREFIX_DIGITS) {
        return None;
    }
    let value = p
        .bytes()
        .fold(0, |n, c| n * DECIMAL_BASE + i64::from(c - b'0'));
    (0..=PARSE_PREFIX).contains(&value).then_some(value)
}

/// A word of ASCII letters.
fn letters(w: &str) -> bool {
    !w.is_empty() && w.bytes().all(|c| c.is_ascii_alphabetic())
}

/// Words of ASCII letters separated by single spaces.
fn letter_words(s: &str) -> bool {
    s.split(' ').all(letters)
}

/// The JSON object Snowflake gives for `fields`, keys in byte order.
fn object(fields: &[(&str, String)]) -> String {
    let mut sorted = fields.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    let body: Vec<String> = sorted
        .iter()
        .map(|(key, value)| format!("\"{key}\":{value}"))
        .collect();
    format!("{{{}}}", body.join(","))
}

/// The reader's PARSE_IP of `raw`, as the output wrapper writes it.
fn parse_outcome(raw: &str, parse: &Parse, node: &Value) -> Result<Outcome, Refusal> {
    let unsupported = || {
        raise_of(node, UNSUPPORTED)
            .map(Outcome::Raise)
            .ok_or_else(invalid)
    };
    let failed = |reason: &str| {
        if parse.permissive {
            Ok(Outcome::Text(object(&[("error", format!("\"{reason}\""))])))
        } else {
            raise_of(node, &format!(": Error parsing IP: {reason}"))
                .map(Outcome::Raise)
                .ok_or_else(invalid)
        }
    };
    let parts: Vec<&str> = raw.split('/').collect();
    let s = parts[0];
    let prefix = match parts.as_slice() {
        [_] => None,
        [_, p] => match prefix_digits(p) {
            Some(p) => Some(p),
            None => return unsupported(),
        },
        _ => return unsupported(),
    };
    let common = |family: i64, fields: String| -> Vec<(&'static str, String)> {
        vec![
            ("snowflake$type", "\"ip_address\"".to_owned()),
            ("ip_type", format!("\"{}\"", parse.kind)),
            ("host", format!("\"{s}\"")),
            (
                "netmask_prefix_length",
                prefix.map_or("null".to_owned(), |p| p.to_string()),
            ),
            ("family", family.to_string()),
            ("ip_fields", fields),
        ]
    };
    if let Some(octets) = dotted(s) {
        let n = octets
            .iter()
            .zip(1..)
            .map(|(o, i)| o << (OCTET_BITS * (OCTETS as i64 - i)))
            .sum::<i64>();
        let low = prefix.map(|p| (n >> (PARSE_PREFIX - p)) << (PARSE_PREFIX - p));
        if parse.cidr && low != Some(n) {
            return unsupported();
        }
        let mut fields = common(4, format!("[{n},0,0,0]"));
        fields.push(("ipv4", n.to_string()));
        if let (Some(p), Some(low)) = (prefix, low) {
            fields.push(("ipv4_range_start", low.to_string()));
            fields.push((
                "ipv4_range_end",
                (low + (1_i64 << (PARSE_PREFIX - p)) - 1).to_string(),
            ));
        }
        return Ok(Outcome::Text(object(&fields)));
    }
    if prefix.is_some() {
        return unsupported();
    }
    if dotted_digits(s) {
        return failed(OVERFLOW);
    }
    if letter_words(s) {
        return failed(BAD_TEXT);
    }
    if parse.cidr || !ipv6(s) {
        return unsupported();
    }
    let words = words(s);
    let hex: String = words
        .iter()
        .map(|w| format!("{:0>4}", w.to_uppercase()))
        .collect();
    let lowered = words
        .iter()
        .map(|w| {
            Ok(format!(
                "{:x}",
                i64::from_str_radix(w, 16).map_err(|_| invalid())?
            ))
        })
        .collect::<Result<Vec<_>, Refusal>>()?;
    if compressed(&lowered) != s {
        return unsupported();
    }
    let mut fields: Vec<String> = Vec::new();
    for i in (0..hex.len()).step_by(FIELD_DIGITS) {
        let field = i64::from_str_radix(&hex[i..i + FIELD_DIGITS], 16).map_err(|_| invalid())?;
        fields.push(field.to_string());
    }
    let mut object_fields = common(6, format!("[{}]", fields.join(",")));
    object_fields.push(("hex_ipv6", format!("\"{hex}\"")));
    Ok(Outcome::Text(object(&object_fields)))
}

/// A reader PARSE_IP of a closed text column, as a lookup of each literal's object.
pub(super) fn parsed_ip_lookup(
    node: &Value,
    input: &DatabricksInput,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some(parse) = parse(node)? else {
        return Ok(None);
    };
    let sql = match operand(&parse.text, input, true)? {
        Operand::Literal(None) => "CAST(NULL AS STRING)".to_owned(),
        Operand::Literal(Some(v)) => rendered(parse_outcome(&v, &parse, node)?),
        Operand::Column(key, values) => {
            let mut distinct: Vec<&String> = values.iter().flatten().collect();
            distinct.sort_unstable();
            distinct.dedup();
            let mut sql = format!("CASE WHEN `{key}` IS NULL THEN CAST(NULL AS STRING)");
            for v in distinct {
                let value = rendered(parse_outcome(v, &parse, node)?);
                sql.push_str(&format!(
                    " WHEN `{key}` = {} THEN {value}",
                    string_literal(v)
                ));
            }
            sql.push_str(" END");
            sql
        }
    };
    Ok(Some((sql, DuckdbType::Json)))
}
