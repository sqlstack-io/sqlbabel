//! DuckDB's JSON functions over ClickHouse text. Both engines read standard JSON alike, so every known document must be standard JSON, whole integers aside from the reads that compare text only.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, literal, typed, unsupported,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_lists::not_null;
use crate::duckdb::conversion::_helpers::support::tree::{field, list, understood};
use crate::duckdb::conversion::constants::{CLICKHOUSE_NULL_KEYS_ERROR, JSON_INDEX_DIGITS};

/// The start of a bare word DuckDB's JSON reader takes as NaN.
const NAN_WORD: &str = "nan";
/// The start of a bare word DuckDB's JSON reader takes as an infinity.
const INFINITY_WORD: &str = "inf";
use crate::duckdb::conversion::models::{Constant, DuckdbType, Element, Emitted};

/// Refuse JSON unless standard with whole integers only: the numbers DuckDB and ClickHouse print alike.
fn plain_json(text: &str) -> Result<(), Refusal> {
    if let Err(_error) = serde_json::from_str::<Value>(text) {
        return Err(unsupported("JSON text"));
    }
    let mut in_string = false;
    let mut escaped = false;
    let mut number = String::new();
    for c in text.chars().chain([' ']) {
        if in_string {
            escaped = !escaped && c == '\\';
            in_string = escaped || c != '"';
            continue;
        }
        if c == '-' || c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        if matches!(c, '.' | 'e' | 'E') && !number.is_empty() {
            return Err(unsupported("JSON number"));
        }
        if !number.is_empty() {
            json_integer(&number)?;
            number.clear();
        }
        in_string = c == '"';
    }
    Ok(())
}

/// `json(text)` of a known text DuckDB prints back as it is written, as that JSON constant: plain JSON with no space between tokens, no escape or control character in a string, and no `-0`; `None` for any other node.
pub(crate) fn json_constant(node: &Value, log: &ProvenanceLog) -> Result<Option<Emitted>, Refusal> {
    let Some(call) = node.get("function") else {
        return Ok(None);
    };
    if !call["name"]
        .as_str()
        .is_some_and(|name| name.eq_ignore_ascii_case("json"))
    {
        return Ok(None);
    }
    let call = understood(call, "function", &["name", "args", "set_quantifier"])?;
    let ([text], Some("none")) = (list(call, "args"), field(call, "set_quantifier").as_str())
    else {
        return Err(unsupported("json"));
    };
    let mut value = literal(text, log)?;
    let Some(Constant::Text(text)) = &value.constant else {
        return Err(unsupported("json"));
    };
    plain_json(text)?;
    if !printed_as_written(text) {
        return Err(unsupported("JSON spelling"));
    }
    value.data_type = DuckdbType::Json;
    Ok(Some(value))
}

/// Whether plain JSON `text` has no space between tokens, no escape or control character in a string and no `-0`, the spellings DuckDB's `json` prints otherwise.
fn printed_as_written(text: &str) -> bool {
    let mut in_string = false;
    let mut previous = ' ';
    for c in text.chars() {
        if in_string {
            if c == '\\' || c.is_control() {
                return false;
            }
            in_string = c != '"';
        } else if c.is_whitespace() || previous == '-' && c == '0' {
            return false;
        } else {
            in_string = c == '"';
        }
        previous = c;
    }
    true
}

/// Refuse a JSON integer outside Int64 when negative or outside UInt64 otherwise, which ClickHouse cannot parse.
fn json_integer(token: &str) -> Result<(), Refusal> {
    let fits = if token.starts_with('-') {
        token.parse::<i64>().map(|_| ())
    } else {
        token.parse::<u64>().map(|_| ())
    };
    fits.map_err(|_| unsupported("JSON number"))
}

/// A `$.key` or `$.key[n]` path, or a bare `key`, which DuckDB reads as `$.key`, as ClickHouse JSON accessor arguments, whose indexes count from one.
fn json_path(path: &str) -> Result<(String, Option<u32>), Refusal> {
    let rest = match path.strip_prefix("$.") {
        Some(rest) => rest,
        None if !path.starts_with(['$', '/']) && !path.contains('[') => path,
        None => return Err(unsupported("JSON path")),
    };
    let (key, index) = match rest.split_once('[') {
        Some((key, tail)) => {
            let n = tail
                .strip_suffix(']')
                .ok_or_else(|| unsupported("JSON path"))?;
            if n.is_empty()
                || n.len() >= JSON_INDEX_DIGITS
                || !n.bytes().all(|b| b.is_ascii_digit())
            {
                return Err(unsupported("JSON path"));
            }
            let n: u32 = n.parse().map_err(|_| unsupported("JSON path"))?;
            (key, Some(n + 1))
        }
        None => (rest, None),
    };
    if key.is_empty()
        || key.starts_with(|c: char| c.is_ascii_digit())
        || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(unsupported("JSON path"));
    }
    Ok((format!("'{key}'"), index))
}

/// json_extract and json_extract_string at a simple path: a missing path reads NULL, a null value `null`.
pub(crate) fn json_read(
    name: &str,
    args: (&str, &[Value]),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let (j, nodes) = args;
    let [document, path] = nodes else {
        return Err(unsupported(name));
    };
    let (at, has) = located(j, path, log)?;
    documents(document, input, log)?;
    for value in input.values(document, log)? {
        if let Constant::Text(text) = value
            && separates_lines(&text)
        {
            return Err(unsupported("JSON line separator"));
        }
    }
    if matches!(name, "json_extract") {
        let raw = format!("if({has}, JSONExtractRaw({j}, {at}), NULL)");
        return Ok((typed(&raw, DuckdbType::Json)?, DuckdbType::Json));
    }
    let kind = format!("JSONType({j}, {at})");
    let text = format!(
        "if({has} AND {kind} != 'Null', if({kind} = 'String', JSONExtractString({j}, {at}), JSONExtractRaw({j}, {at})), NULL)"
    );
    Ok((typed(&text, DuckdbType::Varchar)?, DuckdbType::Varchar))
}

/// Each known document of `node`, refused unless standard JSON with whole integers only; `None` for NULL.
fn documents(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Vec<Option<Value>>, Refusal> {
    input
        .values(node, log)?
        .into_iter()
        .map(|value| match value {
            Constant::Null => Ok(None),
            Constant::Text(text) => {
                plain_json(&text)?;
                if negative_zero(&text) {
                    return Err(unsupported("JSON number"));
                }
                serde_json::from_str(&text)
                    .map(Some)
                    .map_err(|_| unsupported("JSON text"))
            }
            _ => Err(unsupported("JSON text")),
        })
        .collect()
}

/// Whether `text` holds U+2028 or U+2029, raw or escaped, which ClickHouse escapes in raw JSON and DuckDB writes raw.
fn separates_lines(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    text.contains(['\u{2028}', '\u{2029}'])
        || lower.contains("\\u2028")
        || lower.contains("\\u2029")
}

/// Whether a number of `text` is written `-0`, which DuckDB types as signed and ClickHouse reads as zero.
fn negative_zero(text: &str) -> bool {
    text.split(|c: char| c != '-' && !c.is_ascii_digit())
        .any(|token| matches!(token, "-0"))
}

/// A literal path's ClickHouse accessor arguments after the document, and the test that `j` holds it: an index reads only inside an array.
fn located(j: &str, path: &Value, log: &ProvenanceLog) -> Result<(String, String), Refusal> {
    let Some(Constant::Text(path)) = literal(path, log)?.constant else {
        return Err(unsupported("JSON path"));
    };
    let (key, index) = json_path(&path)?;
    Ok(match index {
        Some(n) => (
            format!("{key}, {n}"),
            format!("(JSONType({j}, {key}) = 'Array' AND JSONHas({j}, {key}, {n}))"),
        ),
        None => (key.clone(), format!("JSONHas({j}, {key})")),
    })
}

/// Refuse text whose validity the engines judge apart: DuckDB also reads trailing commas, NaN, Infinity, integers past 64 bits and numbers past a double's range, and the reader stops at its nesting limit.
fn valid_alike(text: &str) -> Result<(), Refusal> {
    let refused = || unsupported("JSON validity");
    if special_number(text) || trailing_comma(text) {
        return Err(refused());
    }
    match serde_json::from_str::<Value>(text) {
        Ok(_) => {
            let mut token = String::new();
            for c in outside_strings(text).chain([' ']) {
                if c == '-' || c.is_ascii_alphanumeric() || c == '.' || c == '+' {
                    token.push(c);
                    continue;
                }
                if token.starts_with(|c: char| c == '-' || c.is_ascii_digit())
                    && !token.contains(['.', 'e', 'E'])
                {
                    json_integer(&token).map_err(|_| refused())?;
                }
                token.clear();
            }
            Ok(())
        }
        Err(error)
            if (error.is_syntax() || error.is_eof())
                && !error.to_string().contains("out of range")
                && !error.to_string().contains("recursion") =>
        {
            Ok(())
        }
        Err(_) => Err(refused()),
    }
}

/// Whether a bare word of `text` outside strings reads as DuckDB's NaN or infinity, which it takes in any case and with a sign, and ClickHouse rejects.
fn special_number(text: &str) -> bool {
    let words: String = outside_strings(text).collect();
    words
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(str::to_ascii_lowercase)
        .any(|word| word.starts_with(NAN_WORD) || word.starts_with(INFINITY_WORD))
}

/// The characters of `text` outside its string literals, each literal read as one space.
fn outside_strings(text: &str) -> impl Iterator<Item = char> + '_ {
    let mut in_string = false;
    let mut escaped = false;
    text.chars().filter_map(move |c| {
        if in_string {
            escaped = !escaped && c == '\\';
            in_string = escaped || c != '"';
            return (!in_string).then_some(' ');
        }
        in_string = c == '"';
        (!in_string).then_some(c)
    })
}

/// Whether a comma outside strings comes last before a closing bracket.
fn trailing_comma(text: &str) -> bool {
    let mut last = ' ';
    for c in outside_strings(text).filter(|c| !c.is_whitespace()) {
        if matches!(c, ']' | '}') && last == ',' {
            return true;
        }
        last = c;
    }
    false
}

/// Whether every known document holds `path`, which a ClickHouse array read needs, having no NULL array.
fn holds_path(
    documents: &[Option<Value>],
    path: &Value,
    log: &ProvenanceLog,
) -> Result<bool, Refusal> {
    let Some(Constant::Text(path)) = literal(path, log)?.constant else {
        return Err(unsupported("JSON path"));
    };
    let (key, index) = json_path(&path)?;
    let key = key.trim_matches('\'');
    Ok(documents.iter().all(|document| {
        let value = document.as_ref().and_then(|d| d.get(key));
        match index {
            Some(n) => value
                .and_then(Value::as_array)
                .is_some_and(|items| usize::try_from(n).is_ok_and(|n| n <= items.len())),
            None => value.is_some(),
        }
    }))
}

/// DuckDB's json_valid, json_type, json_array_length, json_exists and json_keys over documents known ahead; `None` for any other call. DuckDB's keys of a document without the path are a NULL list, so json_keys raises there; a path holding no object has [].
pub(crate) fn json_call(
    name: &str,
    (args, nodes): (&[(String, DuckdbType)], &[Value]),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let document = |ty: &DuckdbType| matches!(ty, DuckdbType::Json | DuckdbType::Varchar);
    let Some(((j, ty), node)) = args.first().zip(nodes.first()) else {
        return Ok(None);
    };
    if !document(ty) {
        return Ok(None);
    }
    let path = nodes.get(1);
    match (name, args.len()) {
        ("json_valid", 1) => {
            for value in input.values(node, log)? {
                match value {
                    Constant::Null => {}
                    Constant::Text(text) => valid_alike(&text)?,
                    _ => return Err(unsupported("JSON text")),
                }
            }
            return Ok(Some((
                format!("toBool(isValidJSON({j}))"),
                DuckdbType::Boolean,
            )));
        }
        ("json_type" | "json_array_length" | "json_keys", 1 | 2) | ("json_exists", 2) => {}
        _ => return Ok(None),
    }
    let known = documents(node, input, log)?;
    let (at, has) = match path {
        Some(path) => {
            let (at, has) = located(j, path, log)?;
            (format!(", {at}"), Some(has))
        }
        None => (String::new(), None),
    };
    let present = |sql: String| match &has {
        Some(has) => format!("if({has}, {sql}, NULL)"),
        None => format!("if({j} IS NULL, NULL, {sql})"),
    };
    let (sql, result) = match name {
        "json_type" => {
            let t = format!("toString(JSONType({j}{at}))");
            let named = format!(
                "multiIf({t} = 'Object', 'OBJECT', {t} = 'Array', 'ARRAY', {t} = 'String', 'VARCHAR', {t} = 'Bool', 'BOOLEAN', {t} = 'Null', 'NULL', {t} = 'UInt64', 'UBIGINT', {t} = 'Int64', if(JSONExtractInt({j}{at}) < 0, 'BIGINT', 'UBIGINT'), NULL)"
            );
            (present(named), DuckdbType::Varchar)
        }
        "json_array_length" => {
            let length = present(format!(
                "if(JSONType({j}{at}) = 'Array', JSONLength({j}{at}), 0)"
            ));
            return Ok(Some((
                format!("CAST({length} AS Nullable(UInt64))"),
                DuckdbType::Unsigned { bits: 64 },
            )));
        }
        "json_exists" => (
            format!("toBool({})", has.unwrap_or_default()),
            DuckdbType::Boolean,
        ),
        _ => {
            if known.iter().any(Option::is_none)
                || path.is_some_and(|path| !holds_path(&known, path, log).unwrap_or(false))
            {
                return Err(unsupported("NULL list"));
            }
            let texts = Element::of(DuckdbType::Varchar)
                .map(DuckdbType::List)
                .ok_or_else(|| unsupported(name))?;
            let document = match &has {
                Some(has) => format!(
                    "if(ifNull({has}, 0), assumeNotNull({j}), toString(throwIf(NOT ifNull({has}, 0), '{CLICKHOUSE_NULL_KEYS_ERROR}')))"
                ),
                None => not_null(j),
            };
            return Ok(Some((format!("JSONExtractKeys({document}{at})"), texts)));
        }
    };
    Ok(Some((typed(&sql, result)?, result)))
}
