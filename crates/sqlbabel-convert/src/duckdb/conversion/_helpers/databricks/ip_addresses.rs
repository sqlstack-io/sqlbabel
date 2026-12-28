//! IPADDRESS text, sort keys and truncation of closed literals, computed as the reader's formula does.

use serde_json::Value;
use sqlbabel_blocks::addresses::main::address::address;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::spatial::{invalid, normalized};
use crate::duckdb::conversion::_helpers::databricks::spatial_cells::unify;
use crate::duckdb::conversion::_helpers::databricks::spatial_text::tagged;
use crate::duckdb::conversion::_helpers::support::recognition::parsed_expression as formula;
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
fn untagged(sql: &str) -> String {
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
