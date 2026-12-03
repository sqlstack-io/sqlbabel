//! JSON: `json` and `jsonb` as DuckDB's JSON, literals read at convert time by PostgreSQL's input rules, text read at run time guarded, and the operators, functions and tests that read them.

use crate::postgres::conversion::constants::TUPLE_NODE;
use crate::postgres::text_formats::constants::{
    JSON_QUERY_KIND, POPULATE_VALID_FUNCTION, ROW_TO_JSON_FUNCTION,
};
use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::{guarded, rejected};
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::json_paths::{
    json_delete_path, json_path_call,
};
use crate::postgres::conversion::_helpers::expressions::jsonpath::sql_json_call;
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::expressions::texts::array_items;
use crate::postgres::conversion::_helpers::functions::aggregates::aggregate;
use crate::postgres::conversion::_helpers::queries::records::record_valid;
use crate::postgres::conversion::_helpers::queries::subqueries::{row_values, whole_row};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    field, list, node_kind, outside, outside_function, outside_syntax, refused, refused_function,
    understood,
};
use crate::postgres::conversion::constants::{
    ABSENT_ON_NULL, JSON_AGGREGATE_KINDS, JSON_FIRST_PRINTABLE, JSON_FUNCTIONS, JSON_RULE,
    MINUS_ZERO_DIGITS, NOT_UNIQUE_KEYS, NULL_KEY_ERROR, NULL_ON_NULL, OPTION_NODE, RECORD_SPECIAL,
    UNIQUE_KEYS, ZERO_DIGITS,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};
use crate::postgres::text_formats::constants::{
    EMPTY_CONTAINER, JSON_CONTROLS, JSON_INDEX_STEP, JSON_LENIENT, JSON_MAX_DEPTH, JSON_MAX_DIGITS,
    JSON_RESPACE, JSON_REWRITTEN_TOKENS, JSON_STRING, JSON_SURROGATE, JSON_TEXT_ERROR,
    JSON_UNICODE_ESCAPE, JSONB_UNHELD_ESCAPES, JSONB_UNHELD_TOKENS, LAST_NULL_MEMBER, NULL_MEMBER,
    UNREAD_JSON_ERROR, UNREAD_JSON_TEXT_ERROR,
};

/// A JSON value as PostgreSQL's input reads it, its strings decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Parsed {
    Null,
    True,
    False,
    /// A number as written.
    Number(String),
    String(String),
    Array(Vec<Parsed>),
    /// Members in the order written, duplicates kept.
    Object(Vec<(String, Parsed)>),
}

/// How a JSON literal folds: held in DuckDB's JSON as the type's rules hold it, shown only as written, valid but held by no rule, or rejected by PostgreSQL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum JsonLiteral {
    /// The DuckDB JSON text the value is held as.
    Held(String),
    /// `json` PostgreSQL keeps as written, which no rule reads into.
    Written,
    /// A `jsonb` value no rule holds, such as a number with a fraction.
    Unheld,
    /// Text PostgreSQL rejects as JSON.
    Invalid,
}

/// A reader of JSON text by RFC 8259, as PostgreSQL's lexer reads it.
struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    depth: usize,
    /// Whether the value nests deeper than the rule reads or escapes a lone UTF-16 surrogate, which PostgreSQL may still accept.
    deep: bool,
}

impl Reader<'_> {
    /// Skips the whitespace JSON allows between tokens.
    fn space(&mut self) {
        while matches!(self.text.get(self.at), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    /// Whether `word` comes next, consuming it.
    fn word(&mut self, word: &str) -> bool {
        let found = self.text[self.at..].starts_with(word.as_bytes());
        if found {
            self.at += word.len();
        }
        found
    }

    /// The value that starts here.
    fn value(&mut self) -> Option<Parsed> {
        self.space();
        if self.depth > JSON_MAX_DEPTH {
            self.deep = true;
            return None;
        }
        let value = match self.text.get(self.at)? {
            b'{' => {
                self.at += 1;
                self.depth += 1;
                let mut members: Vec<(String, Parsed)> = Vec::new();
                self.space();
                if !self.word("}") {
                    loop {
                        self.space();
                        let key = self.string()?;
                        self.space();
                        if !self.word(":") {
                            return None;
                        }
                        members.push((key, self.value()?));
                        self.space();
                        if self.word("}") {
                            break;
                        }
                        if !self.word(",") {
                            return None;
                        }
                    }
                }
                self.depth -= 1;
                Parsed::Object(members)
            }
            b'[' => {
                self.at += 1;
                self.depth += 1;
                let mut items: Vec<Parsed> = Vec::new();
                self.space();
                if !self.word("]") {
                    loop {
                        items.push(self.value()?);
                        self.space();
                        if self.word("]") {
                            break;
                        }
                        if !self.word(",") {
                            return None;
                        }
                    }
                }
                self.depth -= 1;
                Parsed::Array(items)
            }
            b'"' => Parsed::String(self.string()?),
            b't' if self.word("true") => Parsed::True,
            b'f' if self.word("false") => Parsed::False,
            b'n' if self.word("null") => Parsed::Null,
            _ => Parsed::Number(self.number()?),
        };
        Some(value)
    }

    /// A number: an optional minus, an integer without leading zeros, an optional fraction and exponent.
    fn number(&mut self) -> Option<String> {
        let start = self.at;
        let digits = |reader: &mut Self| {
            let from = reader.at;
            while reader.text.get(reader.at).is_some_and(u8::is_ascii_digit) {
                reader.at += 1;
            }
            reader.at > from
        };
        self.word("-");
        match self.text.get(self.at)? {
            b'0' => self.at += 1,
            b'1'..=b'9' => {
                digits(self);
            }
            _ => return None,
        }
        if self.word(".") && !digits(self) {
            return None;
        }
        if matches!(self.text.get(self.at), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.text.get(self.at), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if !digits(self) {
                return None;
            }
        }
        let Ok(number) = String::from_utf8(self.text[start..self.at].to_vec()) else {
            return None;
        };
        Some(number)
    }

    /// Four hex digits of a `\u` escape.
    fn code_unit(&mut self) -> Option<u32> {
        let Ok(hex) = std::str::from_utf8(self.text.get(self.at..self.at + 4)?) else {
            return None;
        };
        self.at += 4;
        let Ok(unit) = u32::from_str_radix(hex, 16) else {
            return None;
        };
        Some(unit)
    }

    /// A string, its escapes decoded; a surrogate must pair, as PostgreSQL's lexer requires.
    fn string(&mut self) -> Option<String> {
        if !self.word("\"") {
            return None;
        }
        let mut bytes: Vec<u8> = Vec::new();
        loop {
            let byte = *self.text.get(self.at)?;
            self.at += 1;
            let decoded = match byte {
                b'"' => break,
                0..=0x1F => return None,
                b'\\' => {
                    let escape = *self.text.get(self.at)?;
                    self.at += 1;
                    match escape {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let unit = self.code_unit()?;
                            let code = match unit {
                                0xD800..=0xDBFF => {
                                    let low = match self.word("\\u") {
                                        true => self.code_unit()?,
                                        false => 0,
                                    };
                                    if !(0xDC00..=0xDFFF).contains(&low) {
                                        self.deep = true;
                                        return None;
                                    }
                                    0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00)
                                }
                                0xDC00..=0xDFFF => {
                                    self.deep = true;
                                    return None;
                                }
                                unit => unit,
                            };
                            char::from_u32(code)?
                        }
                        _ => return None,
                    }
                }
                byte => {
                    bytes.push(byte);
                    continue;
                }
            };
            let mut buffer = [0u8; 4];
            bytes.extend_from_slice(decoded.encode_utf8(&mut buffer).as_bytes());
        }
        let Ok(text) = String::from_utf8(bytes) else {
            return None;
        };
        Some(text)
    }
}

/// The JSON value `text` is: `Err(true)` where it nests deeper than the rule reads or escapes a lone surrogate, `Err(false)` where PostgreSQL rejects it.
fn read(text: &str) -> Result<Parsed, bool> {
    let mut reader = Reader {
        text: text.as_bytes(),
        at: 0,
        depth: 0,
        deep: false,
    };
    let value = reader.value();
    reader.space();
    match value {
        Some(value) if reader.at == reader.text.len() => Ok(value),
        _ => Err(reader.deep),
    }
}

/// Whether DuckDB's JSON writes `number` as written: an integer of up to 18 digits, never minus zero.
fn number_held(number: &str) -> bool {
    let digits = number.strip_prefix('-').unwrap_or(number);
    number == ZERO_DIGITS
        || (digits.len() <= JSON_MAX_DIGITS
            && digits.starts_with(|first: char| ('1'..='9').contains(&first))
            && digits.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Whether DuckDB escapes every character of `text` as PostgreSQL does: no NUL, and none of the controls whose `\u` escapes it spells in capitals.
fn string_held(text: &str) -> bool {
    !text
        .chars()
        .any(|character| matches!(character, '\0' | '\x0B' | '\x0E' | '\x0F' | '\x1A'..='\x1F'))
}

/// Whether every part of `value` is held: numbers and strings DuckDB writes as PostgreSQL does, and for `json` no object repeating a key, whose last value PostgreSQL reads and DuckDB's first.
fn held(value: &Parsed, jsonb: bool) -> bool {
    match value {
        Parsed::Null | Parsed::True | Parsed::False => true,
        Parsed::Number(number) => number_held(number),
        Parsed::String(text) => string_held(text),
        Parsed::Array(items) => items.iter().all(|item| held(item, jsonb)),
        Parsed::Object(members) => {
            (jsonb || !repeated_key(members))
                && members
                    .iter()
                    .all(|(key, value)| string_held(key) && held(value, jsonb))
        }
    }
}

/// Whether an object's members repeat a key.
fn repeated_key(members: &[(String, Parsed)]) -> bool {
    let mut keys: Vec<&String> = Vec::new();
    for (key, _) in members {
        if keys.contains(&key) {
            return true;
        }
        keys.push(key);
    }
    false
}

/// `text` as a JSON string, escaped as DuckDB escapes it.
fn escaped(text: &str) -> String {
    let mut out = String::from("\"");
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            control if u32::from(control) < JSON_FIRST_PRINTABLE => {
                out.push_str(&format!("\\u{:04X}", u32::from(control)));
            }
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// `value` as DuckDB writes it, without spaces; for `jsonb` each object's keys as PostgreSQL orders them, shorter first then by bytes, the last of repeated keys kept.
fn written(value: &Parsed, jsonb: bool) -> String {
    match value {
        Parsed::Null => "null".to_owned(),
        Parsed::True => "true".to_owned(),
        Parsed::False => "false".to_owned(),
        Parsed::Number(number) if number == MINUS_ZERO_DIGITS => "0".to_owned(),
        Parsed::Number(number) => number.clone(),
        Parsed::String(text) => escaped(text),
        Parsed::Array(items) => {
            let items: Vec<String> = items.iter().map(|item| written(item, jsonb)).collect();
            format!("[{}]", items.join(","))
        }
        Parsed::Object(members) => {
            let mut kept: Vec<&(String, Parsed)> = Vec::new();
            for member in members {
                match kept.iter().position(|(key, _)| *key == member.0) {
                    Some(index) if jsonb => kept[index] = member,
                    _ => kept.push(member),
                }
            }
            if jsonb {
                kept.sort_by(|(a, _), (b, _)| {
                    (a.len(), a.as_bytes()).cmp(&(b.len(), b.as_bytes()))
                });
            }
            let members: Vec<String> = kept
                .iter()
                .map(|(key, value)| format!("{}:{}", escaped(key), written(value, jsonb)))
                .collect();
            format!("{{{}}}", members.join(","))
        }
    }
}

/// How the string literal `text` folds as `json`, or as `jsonb` when `jsonb`.
pub(crate) fn json_literal(text: &str, jsonb: bool) -> JsonLiteral {
    let value = match read(text) {
        Ok(value) => value,
        Err(true) => return JsonLiteral::Unheld,
        Err(false) => return JsonLiteral::Invalid,
    };
    match (held(&value, jsonb), jsonb) {
        (true, true) => JsonLiteral::Held(written(&value, true)),
        (false, true) => JsonLiteral::Unheld,
        (true, false) if written(&value, false) == text => JsonLiteral::Held(text.to_owned()),
        (_, false) => JsonLiteral::Written,
    }
}

/// The string literal `text` read as `target`, `json` or `jsonb`; `None` for jsonb no rule holds.
pub(crate) fn fold_json(text: &str, target: PostgresType) -> Option<Emitted> {
    let jsonb = target == PostgresType::Jsonb;
    Some(match json_literal(text, jsonb) {
        JsonLiteral::Held(held) => typed(format!("CAST({} AS JSON)", quoted_text(&held)), target),
        JsonLiteral::Written => typed(quoted_text(text), PostgresType::JsonText),
        JsonLiteral::Invalid => typed(
            format!("CAST(error({}) AS JSON)", quoted_text(JSON_TEXT_ERROR)),
            target,
        ),
        JsonLiteral::Unheld => return None,
    })
}

/// SQL true when the text `x` is JSON PostgreSQL reads: DuckDB's reader accepts it and it has no comma before a closing bracket and no NaN or Infinity, which only DuckDB's accepts.
fn json_valid_sql(x: &str) -> String {
    let between = format!("regexp_replace({x}, '{JSON_STRING}', '\"\"', 'g')");
    format!("(json_valid({x}) AND NOT regexp_matches({between}, '{JSON_LENIENT}'))")
}

/// Text read at run time as `json`, kept as written, or as `jsonb`, where a guard raises for a value no rule holds as PostgreSQL's jsonb holds it; text PostgreSQL rejects raises as malformed JSON. For `json`, text with a lone surrogate escape, which DuckDB's reader rejects and PostgreSQL's json accepts, raises as unread.
pub(crate) fn read_json(source: &Emitted, target: PostgresType) -> Emitted {
    let x = &source.sql;
    let valid = json_valid_sql(x);
    let malformed = quoted_text(JSON_TEXT_ERROR);
    match target {
        PostgresType::Jsonb => {
            let between = format!("regexp_replace({x}, '{JSON_STRING}', '\"\"', 'g')");
            typed(
                format!(
                    "(CASE WHEN {x} IS NULL THEN NULL WHEN NOT {valid} THEN CAST(error({malformed}) AS JSON) \
                     WHEN CAST(json({x}) AS VARCHAR) = {x} AND NOT regexp_matches({between}, '{JSONB_UNHELD_TOKENS}') \
                     AND NOT regexp_matches({x}, '{JSONB_UNHELD_ESCAPES}') THEN CAST({x} AS JSON) \
                     ELSE CAST(error('{UNREAD_JSON_ERROR}') AS JSON) END)"
                ),
                PostgresType::Jsonb,
            )
        }
        _ => typed(
            format!(
                "(CASE WHEN {valid} THEN {x} WHEN regexp_matches({x}, '{JSON_SURROGATE}') \
                 THEN error('{UNREAD_JSON_ERROR}') WHEN {x} IS NOT NULL THEN error({malformed}) END)"
            ),
            PostgresType::JsonText,
        ),
    }
}

/// jsonb's text as PostgreSQL writes it: DuckDB's, a space after each `,` and `:` between strings. A comma appended and cut again keeps every match of the scan starting between tokens, never inside a string.
pub(crate) fn jsonb_text(sql: &str) -> String {
    format!(
        "left(regexp_replace(CAST({sql} AS VARCHAR) || ',', '{JSON_RESPACE}', '\\1\\2 ', 'g'), -2)"
    )
}

/// A JSON value's text as `->>` gives it: a string decoded, JSON null as NULL, anything else as the type writes it.
fn value_text(sql: &str, data_type: PostgresType) -> String {
    match data_type {
        PostgresType::Jsonb => format!(
            "(CASE WHEN json_type({sql}) IN ('OBJECT', 'ARRAY') THEN {} ELSE json_extract_string({sql}, '$') END)",
            jsonb_text(sql)
        ),
        _ => format!("json_extract_string({sql}, '$')"),
    }
}

/// A cast from `json` or `jsonb`: to text as the type writes it, jsonb to json as its text; `None` for any other target.
pub(crate) fn cast_from_json(source: &Emitted, target: PostgresType) -> Option<Emitted> {
    use PostgresType as T;
    let x = &source.sql;
    Some(match (source.data_type, target) {
        (from, to) if from == to => source.clone(),
        (T::Json, T::Text | T::Varchar) => typed(format!("CAST({x} AS VARCHAR)"), target),
        (T::JsonText, T::Text | T::Varchar) => typed(x.clone(), target),
        (T::Jsonb, T::Text | T::Varchar) => typed(jsonb_text(x), target),
        (T::Jsonb, T::Json) => typed(jsonb_text(x), T::JsonText),
        _ => return None,
    })
}

/// `-> key`: the member of an object under `key`, NULL for any other value; a word key reads as a DuckDB path.
fn member(x: &str, key: &Emitted) -> String {
    match &key.literal {
        Some(Literal::Text(word)) if is_word(word) => format!("json_extract({x}, '$.{word}')"),
        _ => format!(
            "(CASE WHEN json_type({x}) = 'OBJECT' THEN CAST({x} AS MAP(VARCHAR, JSON))[{}] END)",
            key.sql
        ),
    }
}

/// Whether `key` is a word a DuckDB path names as written: a letter or `_`, then letters, digits and `_`.
fn is_word(key: &str) -> bool {
    let mut characters = key.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
}

/// `-> index`: an array's element, from the end for a negative index, NULL outside it and for any other value.
fn element(x: &str, index: &Emitted) -> String {
    match &index.literal {
        Some(Literal::Number(number)) => match number.parse::<i64>() {
            Ok(value) if value < 0 => format!("json_extract({x}, '$[#{value}]')"),
            Ok(value) => format!("json_extract({x}, '$[{value}]')"),
            Err(_) => "CAST(NULL AS JSON)".to_owned(),
        },
        _ => format!("json_extract({x}, {})", index.sql),
    }
}

/// `#> path`: the value at a path of keys and array indexes, which PostgreSQL reads as `strtol` reads them; a path of words reads as one DuckDB path.
fn at_path(x: &str, path: &Emitted) -> Result<String, Refusal> {
    if let Some(Literal::Text(text)) = &path.literal {
        let Some(items) = array_items(text) else {
            return Err(refused(
                "literal",
                "no rule reads this text as PostgreSQL reads a text[] path".to_owned(),
            ));
        };
        if items.iter().any(Option::is_none) {
            return Ok("CAST(NULL AS JSON)".to_owned());
        }
        let keys: Vec<String> = items.into_iter().flatten().collect();
        if keys.is_empty() {
            return Ok(x.to_owned());
        }
        if keys.iter().all(|key| is_word(key)) {
            return Ok(format!("json_extract({x}, '$.{}')", keys.join(".")));
        }
        let list: Vec<String> = keys.iter().map(|key| quoted_text(key)).collect();
        return Ok(path_steps(x, &format!("[{}]", list.join(", "))));
    }
    Ok(path_steps(x, &path.sql))
}

/// The value at `path`, a DuckDB list of keys, one step at a time: a key in an object, an index in an array.
fn path_steps(x: &str, path: &str) -> String {
    format!(
        "list_reduce({path}, lambda v, k: CASE json_type(v) WHEN 'OBJECT' THEN CAST(v AS MAP(VARCHAR, JSON))[k] \
         WHEN 'ARRAY' THEN json_extract(v, TRY_CAST(regexp_extract(k, '{JSON_INDEX_STEP}', 1) AS INTEGER)) END, CAST({x} AS JSON))"
    )
}

/// Whether `value` is text where a key goes: a text value, or a string or NULL PostgreSQL reads as text.
fn is_key(value: &Emitted) -> bool {
    value.data_type.is_text()
        || value.data_type == PostgresType::Null
        || matches!(value.literal, Some(Literal::Text(_)))
}

/// Whether `value` is a `text[]` path or key list: one, a NULL, or a string PostgreSQL reads as one.
pub(crate) fn is_keys(value: &Emitted) -> bool {
    value.data_type == PostgresType::TextArray
        || value.data_type == PostgresType::Null
        || matches!(value.literal, Some(Literal::Text(_)))
}

/// `value` as a text[] in DuckDB, its literal read as PostgreSQL's array input reads it.
pub(crate) fn keys_sql(value: &Emitted) -> Result<String, Refusal> {
    match (&value.literal, value.data_type) {
        (Some(Literal::Text(text)), _) => {
            let Some(items) = array_items(text) else {
                return Err(refused(
                    "literal",
                    "no rule reads this text as PostgreSQL reads a text[]".to_owned(),
                ));
            };
            let items: Vec<String> = items
                .iter()
                .map(|item| item.as_deref().map_or("NULL".to_owned(), quoted_text))
                .collect();
            Ok(format!("CAST([{}] AS VARCHAR[])", items.join(", ")))
        }
        (_, PostgresType::Null) => Ok("CAST(NULL AS VARCHAR[])".to_owned()),
        _ => Ok(value.sql.clone()),
    }
}

/// `value` as text in DuckDB, a NULL typed as VARCHAR.
fn key_sql(value: &Emitted) -> String {
    match value.data_type {
        PostgresType::Null => "CAST(NULL AS VARCHAR)".to_owned(),
        _ => value.sql.clone(),
    }
}

/// The construct a refusal of a JSON operator names: the typed key of one spelled alike for other types, else the operator.
fn operator_refusal(name: &str, reason: String) -> Refusal {
    match name {
        "-" => outside_syntax("json_minus", reason),
        "||" => outside_syntax("json_bar_bar", reason),
        _ => outside(&format!("operator {name}"), reason),
    }
}

/// A JSON operator, `->`, `->>`, `#>`, `#>>`, `?`, `?|`, `?&` or `#-`; `None` when the left operand is no JSON value.
pub(crate) fn json_operator(
    name: &str,
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    use PostgresType as T;
    if !matches!(left.data_type, T::Json | T::Jsonb | T::JsonText) {
        return None;
    }
    let _rule = site.log.rule(JSON_RULE);
    let data_type = left.data_type;
    if data_type == T::JsonText {
        return Some(Err(operator_refusal(
            name,
            "no rule reads json read or built at run time, which DuckDB's JSON does not hold as written".to_owned(),
        )));
    }
    let x = &left.sql;
    let jsonb = data_type == T::Jsonb;
    let unsupported = || {
        operator_refusal(
            name,
            format!(
                "PostgreSQL has no {name} of {} and {}",
                data_type.name(),
                right.data_type.name()
            ),
        )
    };
    let integer = matches!(right.data_type, T::Integer | T::SmallInt)
        || matches!(&right.literal, Some(Literal::Number(number)) if number.parse::<i32>().is_ok());
    let converted = match name {
        "->" | "->>" => {
            let value = match () {
                _ if integer => element(x, right),
                _ if right.data_type == T::Null => "CAST(NULL AS JSON)".to_owned(),
                _ if is_key(right) => member(x, right),
                _ => return Some(Err(unsupported())),
            };
            match name {
                "->" => Ok(typed(value, data_type)),
                _ => Ok(typed(value_text(&value, data_type), T::Text)),
            }
        }
        "#>" | "#>>" if is_keys(right) && right.data_type != T::Null => at_path(x, right).map(|value| match name {
            "#>" => typed(value, data_type),
            _ => typed(value_text(&value, data_type), T::Text),
        }),
        "?" if jsonb && is_key(right) => {
            let k = key_sql(right);
            Ok(typed(
                format!(
                    "(CASE json_type({x}) WHEN 'OBJECT' THEN list_contains(json_keys({x}), {k}) \
                     WHEN 'ARRAY' THEN list_contains(json_extract({x}, '$[*]'), to_json({k})) ELSE {x} = to_json({k}) END)"
                ),
                T::Boolean,
            ))
        }
        "#-" if jsonb && is_keys(right) && right.data_type != T::Null => json_delete_path(left, right),
        "?|" | "?&" if jsonb && is_keys(right) => keys_sql(right).map(|p| {
            let call = match name {
                "?|" => "list_has_any",
                _ => "list_has_all",
            };
            let strings = format!("list_transform({p}, lambda k: to_json(k))");
            let body = format!(
                "CASE json_type({x}) WHEN 'OBJECT' THEN {call}(json_keys({x}), {p}) \
                 WHEN 'ARRAY' THEN {call}(json_extract({x}, '$[*]'), {strings}) ELSE {call}([{x}], {strings}) END"
            );
            let args = [left.clone(), right.clone()];
            typed(guarded(&args, &[], &body, "BOOLEAN"), T::Boolean)
        }),
        _ => Err(unsupported()),
    };
    Some(converted)
}

/// jsonb `-`: an object without a key or keys, an array without the strings among them or without an element; PostgreSQL raises for a scalar, and for an object less an index. `None` when the left operand is no jsonb.
pub(crate) fn json_minus(
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    use PostgresType as T;
    if !matches!(left.data_type, T::Json | T::Jsonb | T::JsonText) {
        return None;
    }
    let _rule = site.log.rule(JSON_RULE);
    if left.data_type != T::Jsonb {
        return Some(Err(operator_refusal(
            "-",
            format!("PostgreSQL has no - of {}", left.data_type.name()),
        )));
    }
    let x = &left.sql;
    let kind = format!("json_type({x})");
    let scalar = (
        format!("{kind} NOT IN ('OBJECT', 'ARRAY')"),
        rejected("cannot delete from scalar"),
    );
    let elements = format!("json_extract({x}, '$[*]')");
    let integer = matches!(right.data_type, T::Integer | T::SmallInt)
        || matches!(&right.literal, Some(Literal::Number(number)) if number.parse::<i32>().is_ok());
    let (body, checks) = if integer {
        let position = match &right.literal {
            Some(Literal::Number(number)) => match number.parse::<i64>() {
                Ok(value) if value < 0 => format!("json_array_length({x}) + {}", value + 1),
                Ok(value) => (value + 1).to_string(),
                Err(_) => {
                    return Some(Err(operator_refusal(
                        "-",
                        "no rule reads this index".to_owned(),
                    )));
                }
            },
            _ => format!(
                "(CASE WHEN {n} < 0 THEN json_array_length({x}) + {n} + 1 ELSE CAST({n} AS BIGINT) + 1 END)",
                n = right.sql
            ),
        };
        (
            format!("to_json(list_filter({elements}, lambda e, i: i <> {position}))"),
            vec![
                (
                    format!("{kind} = 'OBJECT'"),
                    rejected("cannot delete from object using integer index"),
                ),
                scalar,
            ],
        )
    } else if right.data_type == T::TextArray {
        let p = &right.sql;
        (
            format!(
                "(CASE WHEN {kind} = 'OBJECT' THEN to_json(map_from_entries(list_filter(map_entries(CAST({x} AS MAP(VARCHAR, JSON))), \
                 lambda e: NOT list_contains({p}, e['key'])))) \
                 ELSE to_json(list_filter({elements}, lambda e: NOT list_contains(list_transform({p}, lambda k: to_json(k)), e))) END)"
            ),
            vec![scalar],
        )
    } else if is_key(right) && right.data_type != T::Null {
        let k = key_sql(right);
        (
            format!(
                "(CASE WHEN {kind} = 'OBJECT' THEN json_merge_patch({x}, json_object({k}, NULL)) \
                 ELSE to_json(list_filter({elements}, lambda e: e <> to_json({k}))) END)"
            ),
            vec![scalar],
        )
    } else {
        return Some(Err(operator_refusal(
            "-",
            format!("no rule converts jsonb - {}", right.data_type.name()),
        )));
    };
    Some(Ok(typed(
        guarded(&[left.clone(), right.clone()], &checks, &body, "JSON"),
        T::Jsonb,
    )))
}

/// A converted argument of a JSON function, and whether VARIADIC passed it.
struct Argument {
    value: Emitted,
    variadic: bool,
}

/// A JSON function of its argument nodes; `None` for other names. A refusal of arguments PostgreSQL rejects is outside the rule; a path editor's refusal of a jsonb, a `text[]` path and a jsonb value, each possibly NULL or an untyped string, keeps its own label, since PostgreSQL takes those arguments.
pub(crate) fn json_function(
    name: &str,
    nodes: &[Value],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    if matches!(name, "row_to_json" | "to_json")
        && let Some(row) = nodes.first().and_then(|node| row_fields(node, site))
    {
        let _rule = site.log.rule(JSON_RULE);
        return Some(row.and_then(|fields| row_json(name, &fields, &nodes[1..], site)));
    }
    if name == POPULATE_VALID_FUNCTION
        && let Some(valid) = record_valid(nodes, site)
    {
        return Some(valid);
    }
    if !JSON_FUNCTIONS.contains(&name) {
        return None;
    }
    let _rule = site.log.rule(JSON_RULE);
    let mut args: Vec<Argument> = Vec::new();
    for node in nodes {
        let (inner, variadic) = match node_kind(node) {
            Some(("variadic", payload)) => match understood(payload, "variadic", &["this"]) {
                Ok(variadic) => (field(variadic, "this"), true),
                Err(refusal) => return Some(Err(refusal)),
            },
            _ => (node, false),
        };
        match expression(inner, site) {
            Ok(value) => args.push(Argument { value, variadic }),
            Err(refusal) => return Some(Err(refusal)),
        }
    }
    let takes = |at: usize, types: &[PostgresType]| {
        args.get(at).is_some_and(|argument| {
            types.contains(&argument.value.data_type)
                || argument.value.data_type == PostgresType::Null
                || matches!(argument.value.literal, Some(Literal::Text(_)))
        })
    };
    let jsonb = [PostgresType::Jsonb];
    let path = [PostgresType::TextArray, PostgresType::TextArrayText];
    let edits_path = matches!(name, "jsonb_set" | "jsonb_set_lax" | "jsonb_insert")
        && takes(0, &jsonb)
        && takes(1, &path)
        && takes(2, &jsonb);
    Some(json_call(name, &args).map_err(|refusal| match edits_path {
        true => refusal,
        false => outside_function(name, refusal.reason),
    }))
}

/// A row constructor's values named as PostgreSQL names them, `f1`, `f2` and so on.
fn positional_fields(values: Vec<Emitted>) -> Vec<(String, Emitted)> {
    values
        .into_iter()
        .enumerate()
        .map(|(at, value)| (format!("f{}", at + 1), value))
        .collect()
}

/// The named fields of a row constructor, as PostgreSQL names them `f1`, `f2` and so on, or of a relation's whole row; `None` for any other node. A whole row an outer join may leave NULL is refused.
fn row_fields(node: &Value, site: Site<'_>) -> Option<Result<Vec<(String, Emitted)>, Refusal>> {
    if let Some(values) = row_values(node, site) {
        return Some(values.map(positional_fields));
    }
    let row = whole_row(node, site)?;
    Some(match site.scope.outer {
        true => Err(refused(
            "column",
            "no rule writes a whole row an outer join may leave NULL".to_owned(),
        )),
        false => Ok(row),
    })
}

/// `row_to_json(row [, pretty])` or `to_json(row)`: the fields as one JSON object, written as PostgreSQL's `composite_to_json` writes it, with no space, or a line feed and a space after each comma when `pretty` is a literal true.
fn row_json(
    name: &str,
    fields: &[(String, Emitted)],
    rest: &[Value],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let separator = match rest {
        [] => ",",
        [pretty] if name == ROW_TO_JSON_FUNCTION => match expression(pretty, site)?.sql.as_str() {
            "TRUE" => ",\n ",
            "FALSE" => ",",
            _ => {
                return Err(refused_function(
                    name,
                    "no rule reads a pretty flag that is no boolean literal".to_owned(),
                ));
            }
        },
        _ => {
            return Err(refused_function(
                name,
                format!("no rule converts {name} of these arguments"),
            ));
        }
    };
    let mut parts: Vec<String> = Vec::new();
    for (at, (field, value)) in fields.iter().enumerate() {
        let json = to_json(value, PostgresType::Json).ok_or_else(|| {
            refused_function(
                name,
                format!("no rule writes a {} field as JSON", value.data_type.name()),
            )
        })?;
        let key = serde_json::to_string(field).unwrap_or_default();
        let lead = match at {
            0 => "{",
            _ => separator,
        };
        parts.push(quoted_text(&format!("{lead}{key}:")));
        parts.push(format!("coalesce(CAST({} AS VARCHAR), 'null')", json.sql));
    }
    parts.push(quoted_text(match parts.is_empty() {
        true => "{}",
        false => "}",
    }));
    Ok(typed(
        format!("({})", parts.join(" || ")),
        PostgresType::JsonText,
    ))
}

/// Minified JSON text without the object members whose value is JSON null, at any depth: those a comma follows, then each object's last.
fn strip_nulls(text: &str) -> String {
    format!(
        "regexp_replace(regexp_replace({text}, '{NULL_MEMBER}', '\\1', 'g'), '{LAST_NULL_MEMBER}', '\\1\\2', 'g')"
    )
}

/// One JSON function of converted arguments.
fn json_call(name: &str, args: &[Argument]) -> Result<Emitted, Refusal> {
    use PostgresType as T;
    let values: Vec<&Emitted> = args.iter().map(|argument| &argument.value).collect();
    let variadic = args.iter().any(|argument| argument.variadic);
    let unsupported = || {
        refused_function(
            name,
            format!(
                "no rule converts {name} of {}",
                values
                    .iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
    };
    let typed_for = |value: &Emitted| {
        matches!(
            (name.starts_with("jsonb"), value.data_type),
            (true, T::Jsonb) | (false, T::Json)
        )
    };
    if let Some(edited) = json_path_call(name, &values) {
        return match variadic {
            true => Err(unsupported()),
            false => edited,
        };
    }
    match (name, values.as_slice()) {
        ("json_strip_nulls", [x]) if matches!(x.data_type, T::Json | T::JsonText) && !variadic => {
            let between = format!("regexp_replace({}, '{JSON_STRING}', '\"\"', 'g')", x.sql);
            Ok(typed(
                format!(
                    "(CASE WHEN regexp_matches({between}, '{JSON_REWRITTEN_TOKENS}') \
                     OR regexp_matches({}, '{JSON_UNICODE_ESCAPE}') THEN error('{UNREAD_JSON_ERROR}') ELSE {} END)",
                    x.sql,
                    strip_nulls(&format!("CAST(json({}) AS VARCHAR)", x.sql))
                ),
                T::JsonText,
            ))
        }
        ("jsonb_strip_nulls", [x]) if x.data_type == T::Jsonb && !variadic => Ok(typed(
            format!(
                "CAST({} AS JSON)",
                strip_nulls(&format!("CAST({} AS VARCHAR)", x.sql))
            ),
            T::Jsonb,
        )),
        ("jsonb_pretty", [x]) if x.data_type == T::Jsonb && !variadic => Ok(typed(
            format!(
                "regexp_replace(json_pretty({}), '{EMPTY_CONTAINER}', '\\1\\2\\3\\4' || chr(10) || '\\2\\5', 'g')",
                x.sql
            ),
            T::Text,
        )),
        ("json_typeof" | "jsonb_typeof", [x]) if typed_for(x) && !variadic => {
            let kind = format!("json_type({})", x.sql);
            Ok(typed(
                format!(
                    "(CASE WHEN {kind} IN ('BIGINT', 'UBIGINT', 'DOUBLE') THEN 'number' \
                     WHEN {kind} = 'VARCHAR' THEN 'string' ELSE lower({kind}) END)"
                ),
                T::Text,
            ))
        }
        ("json_array_length" | "jsonb_array_length", [x]) if typed_for(x) && !variadic => {
            let checks = [(
                format!("json_type({}) <> 'ARRAY'", x.sql),
                rejected("cannot get array length of a non-array"),
            )];
            Ok(typed(
                guarded(
                    &[(*x).clone()],
                    &checks,
                    &format!("CAST(json_array_length({}) AS INTEGER)", x.sql),
                    "INTEGER",
                ),
                T::Integer,
            ))
        }
        (
            "json_extract_path"
            | "json_extract_path_text"
            | "jsonb_extract_path"
            | "jsonb_extract_path_text",
            [x, rest @ ..],
        ) if typed_for(x) && !args[0].variadic => {
            let path = match (rest, args.get(1).is_some_and(|argument| argument.variadic)) {
                ([path], true) if is_keys(path) => (*path).clone(),
                (keys, false) if keys.iter().all(|key| is_key(key)) => {
                    let keys: Vec<String> = keys.iter().map(|key| key_sql(key)).collect();
                    typed(
                        format!("CAST([{}] AS VARCHAR[])", keys.join(", ")),
                        T::TextArray,
                    )
                }
                _ => return Err(unsupported()),
            };
            let value = at_path(&x.sql, &path)?;
            Ok(match name.ends_with("_text") {
                true => typed(value_text(&value, x.data_type), T::Text),
                false => typed(value, x.data_type),
            })
        }
        ("to_json" | "to_jsonb" | "array_to_json" | "json_scalar", [value]) if !variadic => {
            let target = match name {
                "to_jsonb" => T::Jsonb,
                _ => T::Json,
            };
            let allowed = match name {
                "array_to_json" => value.data_type.element().is_some(),
                "json_scalar" => {
                    value.data_type.is_integral()
                        || value.data_type.is_text()
                        || value.data_type == T::Boolean
                }
                _ => !matches!(value.literal, Some(Literal::Text(_))),
            };
            if !allowed || value.data_type == T::Null {
                return Err(unsupported());
            }
            to_json(value, target).ok_or_else(unsupported)
        }
        ("json", [value]) if !variadic && value.data_type.is_text() => {
            Ok(read_json(value, T::Json))
        }
        ("json", [value]) if !variadic && matches!(value.literal, Some(Literal::Text(_))) => {
            let Some(Literal::Text(text)) = &value.literal else {
                return Err(unsupported());
            };
            fold_json(text, T::Json).ok_or_else(unsupported)
        }
        ("json_build_array" | "jsonb_build_array", [array]) if variadic => {
            if array.data_type.element().is_none() {
                return Err(unsupported());
            }
            let x = &array.sql;
            let strings = controls_check(&format!("array_to_string({x}, '')"), array);
            let body = match name {
                "jsonb_build_array" => format!("to_json({x})"),
                _ => format!(
                    "('[' || array_to_string(list_transform({x}, lambda e: coalesce(CAST(to_json(e) AS VARCHAR), 'null')), ', ') || ']')"
                ),
            };
            let target = match name {
                "jsonb_build_array" => T::Jsonb,
                _ => T::JsonText,
            };
            Ok(typed(
                guarded(&[], &strings, &body, &target.duckdb_name()),
                target,
            ))
        }
        ("json_build_object" | "jsonb_build_object", [array])
            if variadic && array.data_type.element().is_some() =>
        {
            Ok(pairs(
                array,
                "argument list must have even number of elements",
                name.starts_with("jsonb"),
            ))
        }
        ("json_object" | "jsonb_object", [array])
            if !variadic && array.data_type == T::TextArray =>
        {
            Ok(pairs(
                array,
                "array must have even number of elements",
                name.starts_with("jsonb"),
            ))
        }
        ("json_serialize", [value]) if !variadic && value.data_type.is_text() => {
            Ok(typed(read_json(value, T::Json).sql, T::Text))
        }
        ("json_serialize", [value]) if !variadic && value.data_type == T::Json => {
            cast_from_json(value, T::Text).ok_or_else(unsupported)
        }
        _ => Err(unsupported()),
    }
}

/// The check that `text` holds no control PostgreSQL's JSON escapes otherwise than DuckDB's, for a value with text in it.
fn controls_check(text: &str, value: &Emitted) -> Vec<(String, String)> {
    match value.data_type {
        PostgresType::TextArray
        | PostgresType::Text
        | PostgresType::Varchar
        | PostgresType::Name => {
            vec![(
                format!("regexp_matches({text}, '{JSON_CONTROLS}')"),
                quoted_text(UNREAD_JSON_TEXT_ERROR),
            )]
        }
        _ => Vec::new(),
    }
}

/// `to_json`, `to_jsonb`, `array_to_json` and `json_scalar` of a number, boolean, text or array, or a JSON value as itself.
pub(crate) fn to_json(value: &Emitted, target: PostgresType) -> Option<Emitted> {
    use PostgresType as T;
    let x = &value.sql;
    match value.data_type {
        from if from == target => return Some(value.clone()),
        T::Jsonb if target == T::Json => return Some(typed(jsonb_text(x), T::JsonText)),
        T::Integer | T::SmallInt | T::BigInt | T::Boolean | T::IntegerArray => {}
        T::Text | T::Varchar | T::Name | T::TextArray => {}
        _ => return None,
    }
    if let Some(Literal::Number(number)) = &value.literal {
        return Some(typed(
            format!("CAST({} AS JSON)", quoted_text(number)),
            target,
        ));
    }
    let text = match value.data_type {
        T::TextArray => format!("array_to_string({x}, '')"),
        _ => x.clone(),
    };
    let checks = controls_check(&text, value);
    Some(typed(
        guarded(&[], &checks, &format!("to_json({x})"), "JSON"),
        target,
    ))
}

/// `json_build_object(VARIADIC array)` or `json_object(text[])`: an object of the array's pairs, each key and value written as PostgreSQL's builders write them, `{"k" : v, ...}`; for jsonb the last of repeated keys kept and the keys in PostgreSQL's order.
fn pairs(array: &Emitted, odd: &str, jsonb: bool) -> Emitted {
    let x = &array.sql;
    let starts = format!("range(1, len({x}) + 1, 2)");
    let mut checks: Vec<(String, String)> = vec![
        (format!("len({x}) % 2 = 1"), rejected(odd)),
        (
            format!("list_bool_or(list_transform({starts}, lambda i: {x}[i] IS NULL))"),
            rejected(NULL_KEY_ERROR),
        ),
    ];
    checks.extend(controls_check(&format!("array_to_string({x}, '')"), array));
    let key = format!("CAST({x}[i] AS VARCHAR)");
    let value = format!("to_json({x}[i + 1])");
    if !jsonb {
        let body = format!(
            "'{{' || array_to_string(list_transform({starts}, lambda i: CAST(to_json({key}) AS VARCHAR) || ' : ' || \
             coalesce(CAST({value} AS VARCHAR), 'null')), ', ') || '}}'"
        );
        return typed(
            guarded(std::slice::from_ref(array), &checks, &body, "VARCHAR"),
            PostgresType::JsonText,
        );
    }
    let kept = format!(
        "list_filter({starts}, lambda i: NOT list_contains(list_transform(range(i + 2, len({x}) + 1, 2), lambda j: CAST({x}[j] AS VARCHAR)), {key}))"
    );
    let body = format!(
        "to_json(map_from_entries(list_transform(list_sort(list_transform({kept}, lambda i: \
         {{'n': strlen({key}), 'key': {key}, 'value': coalesce({value}, CAST('null' AS JSON))}})), \
         lambda e: {{'key': e['key'], 'value': e['value']}})))"
    );
    typed(
        guarded(std::slice::from_ref(array), &checks, &body, "JSON"),
        PostgresType::Jsonb,
    )
}

/// `JSON_ARRAY()` and `JSON_OBJECT()` without arguments: `[]` and `{}`.
pub(crate) fn json_constructor(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let call = understood(payload, "keyword_call", &["kind", "options", "operands"])?;
    let _rule = site.log.rule(JSON_RULE);
    let operands = list(call, "operands");
    let kind = field(call, "kind").as_str().unwrap_or_default();
    if JSON_AGGREGATE_KINDS.contains(&kind) {
        return json_aggregate(kind, operands, list(call, "options"), site);
    }
    if let ("JSON_EXISTS" | "JSON_VALUE" | "JSON_QUERY", [x, path]) = (kind, operands) {
        let wrapper = match list(call, "options") {
            [] => "NONE",
            [option] if kind == JSON_QUERY_KIND => match clause(option) {
                Some(("WRAPPER", [chosen])) => var_text(chosen).unwrap_or_default(),
                _ => "",
            },
            _ => "",
        };
        if wrapper.is_empty() {
            return Err(refused(
                "keyword_call",
                "no rule converts this SQL/JSON function with these clauses".to_owned(),
            ));
        }
        let (x, path) = (expression(x, site)?, expression(path, site)?);
        return sql_json_call(kind, (&x, &path), wrapper);
    }
    if !operands.is_empty() {
        let name = match (
            field(call, "kind").as_str(),
            list(call, "options").is_empty(),
        ) {
            (Some("JSON"), true) => "json",
            (Some("JSON_SCALAR"), true) => "json_scalar",
            (Some("JSON_SERIALIZE"), true) => "json_serialize",
            _ => {
                return Err(refused(
                    "keyword_call",
                    "no rule converts this SQL/JSON function with these clauses".to_owned(),
                ));
            }
        };
        return json_function(name, operands, site)
            .unwrap_or_else(|| Err(refused_function(name, format!("no rule converts {name}"))));
    }
    let absent = |option: &Value| {
        node_kind(option).is_some_and(|(kind, var)| {
            kind == OPTION_NODE && var.get("this").and_then(Value::as_str) == Some(ABSENT_ON_NULL)
        })
    };
    let options = list(call, "options");
    let text = match field(call, "kind").as_str() {
        Some("JSON_ARRAY") if options.iter().all(absent) => "[]",
        Some("JSON_OBJECT") if options.is_empty() => "{}",
        _ => {
            return Err(refused(
                "keyword_call",
                "no rule converts this SQL/JSON constructor".to_owned(),
            ));
        }
    };
    Ok(typed(
        format!("CAST({} AS JSON)", quoted_text(text)),
        PostgresType::Json,
    ))
}

/// An option written as a clause, `(KEYWORDS, value, ...)`: its keywords and values.
pub(crate) fn clause(option: &Value) -> Option<(&str, &[Value])> {
    let (kind, tuple) = node_kind(option)?;
    if kind != TUPLE_NODE {
        return None;
    }
    let (head, values) = tuple.get("expressions")?.as_array()?.split_first()?;
    Some((var_text(head)?, values))
}

/// The keywords of an option written as words alone, such as `ABSENT ON NULL`.
pub(crate) fn var_text(option: &Value) -> Option<&str> {
    match node_kind(option)? {
        (OPTION_NODE, var) => var.get("this")?.as_str(),
        _ => None,
    }
}

/// `JSON_ARRAYAGG` and `JSON_OBJECTAGG` as the aggregate PostgreSQL rewrites them into: `json[b]_agg` or `json[b]_object_agg`, `_unique` for `WITH UNIQUE KEYS` and `_strict` for `ABSENT ON NULL`, jsonb for `RETURNING jsonb`, with the call's `ORDER BY` and `FILTER`.
fn json_aggregate(
    kind: &str,
    operands: &[Value],
    options: &[Value],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let unread = || {
        refused(
            "keyword_call",
            "no rule converts this SQL/JSON function with these clauses".to_owned(),
        )
    };
    let (mut absent, mut unique, mut jsonb) = (false, false, false);
    let (mut order_by, mut filter): (Vec<&Value>, Value) = (Vec::new(), Value::Null);
    for option in options {
        match (var_text(option), clause(option)) {
            (Some(ABSENT_ON_NULL), _) => absent = true,
            (Some(UNIQUE_KEYS), _) => unique = true,
            (Some(NULL_ON_NULL | NOT_UNIQUE_KEYS), _) => {}
            (_, Some(("ORDER BY", ordered))) => {
                order_by = ordered
                    .iter()
                    .map(|key| match node_kind(key) {
                        Some(("ordered", key)) => Ok(key),
                        _ => Err(unread()),
                    })
                    .collect::<Result<_, _>>()?;
            }
            (_, Some(("FILTER", [condition]))) => filter = condition.clone(),
            (_, Some(("RETURNING", [to]))) => {
                jsonb = match node_kind(to).and_then(|(kind, to)| match kind {
                    "data_type" => to.get("data_type")?.as_str(),
                    _ => None,
                }) {
                    Some("json") => false,
                    Some("json_b") => true,
                    _ => return Err(unread()),
                }
            }
            _ => return Err(unread()),
        }
    }
    let (base, args) = match (kind, operands) {
        ("JSON_ARRAYAGG", [value]) => ("agg", vec![value.clone()]),
        ("JSON_OBJECTAGG", [pair]) => match node_kind(pair).and_then(|(kind, tuple)| {
            (kind == TUPLE_NODE).then(|| tuple.get("expressions")?.as_array())?
        }) {
            Some(pair) => ("object_agg", pair.clone()),
            None => return Err(unread()),
        },
        _ => return Err(unread()),
    };
    let name = format!(
        "json{}_{base}{}{}",
        if jsonb { "b" } else { "" },
        if unique { "_unique" } else { "" },
        if absent { "_strict" } else { "" }
    );
    let call = serde_json::json!({
        "name": name,
        "args": args,
        "filter": filter,
        "order_by": order_by,
    });
    aggregate(&call, site)
}

/// `x IS [NOT] JSON [VALUE | SCALAR | ARRAY | OBJECT]`: of text, whether PostgreSQL reads it as JSON of that kind, a guard raising where DuckDB's reading is wider; of a JSON value, whether it is of that kind.
pub(crate) fn json_predicate(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    use PostgresType as T;
    let test = understood(
        payload,
        "is_json",
        &["this", "json_type", "negated", "unique_keys"],
    )?;
    let _rule = site.log.rule(JSON_RULE);
    if !field(test, "unique_keys").is_null() {
        return Err(outside(
            "is_json",
            "no rule reads WITH or WITHOUT UNIQUE KEYS".to_owned(),
        ));
    }
    let kind = match field(test, "json_type").as_str() {
        None | Some("VALUE") => None,
        Some(kind @ ("SCALAR" | "ARRAY" | "OBJECT")) => Some(kind),
        Some(other) => {
            return Err(outside("is_json", format!("no rule reads IS JSON {other}")));
        }
    };
    let negated = field(test, "negated").as_bool() == Some(true);
    let value = expression(field(test, "this"), site)?;
    let x = &value.sql;
    let of_kind = |kind_sql: &str| match kind {
        None => "TRUE".to_owned(),
        Some("ARRAY") => format!("{kind_sql} = 'ARRAY'"),
        Some("OBJECT") => format!("{kind_sql} = 'OBJECT'"),
        Some(_) => format!("{kind_sql} NOT IN ('ARRAY', 'OBJECT')"),
    };
    let sql = match (&value.literal, value.data_type) {
        (Some(Literal::Text(text)), _) => {
            let verdict = match (read(text), kind) {
                (Err(true), _) => {
                    return Err(refused(
                        "is_json",
                        "no rule reads JSON this deep or with a lone surrogate escape as PostgreSQL does".to_owned(),
                    ));
                }
                (Ok(_), None)
                | (Ok(Parsed::Array(_)), Some("ARRAY"))
                | (Ok(Parsed::Object(_)), Some("OBJECT")) => true,
                (Ok(Parsed::Array(_) | Parsed::Object(_)), _) => false,
                (Ok(_), Some("SCALAR")) => true,
                (Ok(_), Some(_)) | (Err(false), _) => false,
            };
            (verdict != negated).to_string().to_ascii_uppercase()
        }
        (_, data_type) if data_type.is_text() => {
            let test = format!(
                "(CASE WHEN {} THEN {} WHEN regexp_matches({x}, '{JSON_SURROGATE}') \
                 THEN CAST(error('{UNREAD_JSON_ERROR}') AS BOOLEAN) WHEN {x} IS NOT NULL THEN FALSE END)",
                json_valid_sql(x),
                of_kind(&format!("json_type({x})"))
            );
            match negated {
                true => format!("(NOT {test})"),
                false => test,
            }
        }
        (_, T::Json | T::Jsonb) => {
            let test = format!(
                "(CASE WHEN {x} IS NOT NULL THEN {} END)",
                of_kind(&format!("json_type({x})"))
            );
            match negated {
                true => format!("(NOT {test})"),
                false => test,
            }
        }
        (_, other) => {
            return Err(outside(
                "is_json",
                format!("PostgreSQL has no IS JSON of {}", other.name()),
            ));
        }
    };
    Ok(typed(sql, T::Boolean))
}

/// A set-returning JSON call: the DuckDB list its rows unnest, and its element from `element`, the row's value; `None` for other names. The `_each` calls give each member as PostgreSQL's text of a `(key, value)` record.
pub(crate) fn json_set(
    name: &str,
    args: &[Emitted],
    element: &str,
) -> Option<Result<(String, Emitted), Refusal>> {
    use PostgresType as T;
    let data_type = match name {
        "json_object_keys"
        | "json_array_elements"
        | "json_array_elements_text"
        | "json_each"
        | "json_each_text" => T::Json,
        "jsonb_object_keys"
        | "jsonb_array_elements"
        | "jsonb_array_elements_text"
        | "jsonb_each"
        | "jsonb_each_text" => T::Jsonb,
        _ => return None,
    };
    let [x] = args else {
        return Some(Err(refused_function(
            name,
            format!("{name} takes one argument"),
        )));
    };
    if x.data_type != data_type {
        return Some(Err(outside_function(
            name,
            format!("no rule converts {name} of {}", x.data_type.name()),
        )));
    }
    let v = &x.sql;
    let text = name.ends_with("_text");
    let (wanted, list_sql, list_type, value) = if name.ends_with("object_keys") {
        (
            "OBJECT",
            format!("json_keys({v})"),
            "VARCHAR[]",
            typed(element.to_owned(), T::Text),
        )
    } else if name.contains("_each") {
        let member = match (text, data_type) {
            (true, _) => value_text("e['value']", data_type),
            (false, T::Jsonb) => format!("coalesce({}, 'null')", jsonb_text("e['value']")),
            (false, _) => "coalesce(CAST(e['value'] AS VARCHAR), 'null')".to_owned(),
        };
        (
            "OBJECT",
            format!(
                "list_transform(map_entries(CAST({v} AS MAP(VARCHAR, JSON))), lambda e: '(' || {} || ',' || {} || ')')",
                record_field("e['key']"),
                record_field(&member)
            ),
            "VARCHAR[]",
            typed(element.to_owned(), T::Record),
        )
    } else {
        (
            "ARRAY",
            format!("json_extract({v}, '$[*]')"),
            "JSON[]",
            match text {
                true => typed(value_text(element, data_type), T::Text),
                false => typed(element.to_owned(), data_type),
            },
        )
    };
    let raised = rejected(&format!("cannot call {name} on this value"));
    Some(Ok((
        format!(
            "unnest(CASE WHEN json_type({v}) = '{wanted}' THEN {list_sql} WHEN {v} IS NOT NULL THEN CAST(error({raised}) AS {list_type}) END)"
        ),
        value,
    )))
}

/// A field of a record as PostgreSQL's `record_out` writes it: nothing for NULL, quoted when empty or holding a quote, backslash, parenthesis, comma or white space, each quote and backslash doubled.
pub(crate) fn record_field(x: &str) -> String {
    format!(
        "(CASE WHEN {x} IS NULL THEN '' WHEN {x} = '' OR regexp_matches({x}, '{RECORD_SPECIAL}') \
         THEN '\"' || replace(replace({x}, '\\', '\\\\'), '\"', '\"\"') || '\"' ELSE {x} END)"
    )
}

/// `value` as jsonb where a jsonb operand goes: one, or a string literal PostgreSQL reads as jsonb; `None` for anything else.
pub(crate) fn as_jsonb(value: &Emitted) -> Option<Result<Emitted, Refusal>> {
    match (&value.literal, value.data_type) {
        (_, PostgresType::Jsonb) => Some(Ok(value.clone())),
        (Some(Literal::Text(text)), _) => {
            Some(fold_json(text, PostgresType::Jsonb).ok_or_else(|| {
                outside_syntax(
                    "json_bar_bar",
                    "no rule holds this jsonb value, such as a number with a fraction".to_owned(),
                )
            }))
        }
        _ => None,
    }
}

/// jsonb `||`: two objects merged, the right's value kept for a shared key and the keys in PostgreSQL's order; otherwise one array of both sides' elements, a scalar or object as one element. `None` when neither operand is JSON.
pub(crate) fn json_concat(
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    use PostgresType as T;
    let json = |value: &Emitted| matches!(value.data_type, T::Json | T::Jsonb | T::JsonText);
    if !(json(left) || json(right)) {
        return None;
    }
    let _rule = site.log.rule(JSON_RULE);
    let (Some(a), Some(b)) = (as_jsonb(left), as_jsonb(right)) else {
        return Some(Err(operator_refusal(
            "||",
            format!(
                "no rule converts {} || {}",
                left.data_type.name(),
                right.data_type.name()
            ),
        )));
    };
    let (a, b) = match (a, b) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(refusal), _) | (_, Err(refusal)) => return Some(Err(refusal)),
    };
    let (x, y) = (&a.sql, &b.sql);
    let elements = |v: &str| {
        format!(
            "(CASE WHEN json_type({v}) = 'ARRAY' THEN json_extract({v}, '$[*]') ELSE [{v}] END)"
        )
    };
    let body = format!(
        "(CASE WHEN json_type({x}) = 'OBJECT' AND json_type({y}) = 'OBJECT' THEN \
         to_json(map_from_entries(list_transform(list_sort(list_transform(map_entries(map_concat(\
         CAST({x} AS MAP(VARCHAR, JSON)), CAST({y} AS MAP(VARCHAR, JSON)))), \
         lambda e: {{'n': strlen(e['key']), 'key': e['key'], 'value': e['value']}})), lambda e: {{'key': e['key'], 'value': e['value']}}))) \
         ELSE to_json(list_concat({}, {})) END)",
        elements(x),
        elements(y)
    );
    Some(Ok(typed(guarded(&[a, b], &[], &body, "JSON"), T::Jsonb)))
}

/// Whether a jsonb literal nests a container in a container, which the containment rule does not read.
fn nests(value: &Emitted) -> Option<bool> {
    let Some(Literal::Text(text)) = &value.literal else {
        return None;
    };
    let Ok(parsed) = read(text) else {
        return None;
    };
    let items: Vec<&Parsed> = match &parsed {
        Parsed::Array(items) => items.iter().collect(),
        Parsed::Object(members) => members.iter().map(|(_, item)| item).collect(),
        _ => Vec::new(),
    };
    Some(
        items
            .into_iter()
            .any(|item| matches!(item, Parsed::Array(_) | Parsed::Object(_))),
    )
}

/// jsonb `@>`, or `<@` when `contained`: of values that nest no container in a container, objects by their members, arrays by their elements, an array holding a scalar, and scalars by equality; a guard raises for nested values, which PostgreSQL compares in depth. `None` when neither operand is JSON.
pub(crate) fn json_contains(
    name: &str,
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    use PostgresType as T;
    let json = |value: &Emitted| matches!(value.data_type, T::Json | T::Jsonb | T::JsonText);
    if !(json(left) || json(right)) {
        return None;
    }
    let _rule = site.log.rule(JSON_RULE);
    let refusal = |reason: String| match name {
        "@>" => outside_syntax("json_at_gt", reason),
        _ => outside_syntax("json_lt_at", reason),
    };
    let (Some(a), Some(b)) = (as_jsonb(left), as_jsonb(right)) else {
        return Some(Err(refusal(format!(
            "PostgreSQL has no {name} of {} and {}",
            left.data_type.name(),
            right.data_type.name()
        ))));
    };
    let (a, b) = match (a, b) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(error), _) | (_, Err(error)) => return Some(Err(error)),
    };
    let (outer, inner) = match name {
        "@>" => (&a, &b),
        _ => (&b, &a),
    };
    if [nests(left), nests(right)].contains(&Some(true)) {
        return Some(Err(refusal(
            "no rule compares jsonb that nests a container in a container".to_owned(),
        )));
    }
    let mut checks: Vec<(String, String)> = Vec::new();
    for (value, written) in [(left, &a), (right, &b)] {
        if nests(value).is_none() {
            let between = format!(
                "regexp_replace(CAST({} AS VARCHAR), '{JSON_STRING}', '\"\"', 'g')",
                written.sql
            );
            checks.push((
                format!("regexp_matches({between}, '[\\[{{].*[\\[{{]')"),
                quoted_text(UNREAD_JSON_ERROR),
            ));
        }
    }
    let (x, y) = (&outer.sql, &inner.sql);
    let entries = |v: &str| format!("map_entries(CAST({v} AS MAP(VARCHAR, JSON)))");
    let body = format!(
        "(CASE WHEN json_type({x}) = 'OBJECT' AND json_type({y}) = 'OBJECT' THEN list_has_all({}, {}) \
         WHEN json_type({x}) = 'ARRAY' AND json_type({y}) = 'ARRAY' THEN list_has_all(json_extract({x}, '$[*]'), json_extract({y}, '$[*]')) \
         WHEN json_type({x}) = 'ARRAY' THEN json_type({y}) <> 'OBJECT' AND list_contains(json_extract({x}, '$[*]'), {y}) \
         WHEN json_type({x}) = 'OBJECT' OR json_type({y}) IN ('OBJECT', 'ARRAY') THEN FALSE ELSE {x} = {y} END)",
        entries(x),
        entries(y)
    );
    Some(Ok(typed(
        guarded(&[a.clone(), b.clone()], &checks, &body, "BOOLEAN"),
        T::Boolean,
    )))
}
