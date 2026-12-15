//! The JSON type and its functions. DuckDB holds a JSON value as JSON text in BigQuery's canonical form; DuckDB's JSON functions write some parts of their results otherwise, so every result passes [`json_form`], which raises the `json_text_form` divergence where they do.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::casts::{float_string, float_text_sql};
use crate::bigquery::conversion::_helpers::expressions::dispatch::{expression, is_null};
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::support::guards::{guarded, quoted_text, typed};
use crate::bigquery::conversion::_helpers::support::json_text::{canonical_json, double_json};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{node_kind, outside_function};
use crate::bigquery::conversion::constants::{
    EXACT_WIDE_NUMBERS, FLOAT64_NAME, HEX_BASE, JSON_ARRAY_NULLS_PATTERN,
    JSON_ARRAY_NULLS_REPLACEMENT, JSON_EXACT_INTEGER, JSON_EXTRACT_NAME, JSON_EXTRACT_SCALAR_NAME,
    JSON_FIRST_PRINTABLE, JSON_KEY_ERROR, JSON_LENIENT_ERROR, JSON_LENIENT_PATTERN,
    JSON_PLAIN_STRING_PATTERN, JSON_READ_ERROR, JSON_REWRITTEN_PATTERN, JSON_RULE,
    JSON_SPACE_PATTERN, JSON_SPACE_REPLACEMENT, JSON_STRING_PATTERN, JSON_SUBSCRIPT_CONSTRUCT,
    JSON_TEXT_FORM_DIVERGENCE, JSON_VALUE_START, JSON_WIDE_NUMBER_PATTERN, LAST_DECIMAL_DIGIT,
    LAX_DECIMAL_TEXT, LAX_EXPONENT_TEXT, LAX_FLOAT_TEXT, LAX_HEX_TEXT, ROUND_WIDE_NUMBERS,
    STRING_NAME,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// The functions of JSON this module converts.
const JSON_FUNCTIONS: &[&str] = &[
    "JSON_QUERY",
    "JSON_VALUE",
    "JSON_EXTRACT",
    "JSON_EXTRACT_SCALAR",
    "JSON_TYPE",
    "INT64",
    "FLOAT64",
    "BOOL",
    "STRING",
    "LAX_INT64",
    "LAX_FLOAT64",
    "LAX_BOOL",
    "LAX_STRING",
    "PARSE_JSON",
    "TO_JSON",
    "TO_JSON_STRING",
    "JSON_OBJECT",
    "JSON_ARRAY",
    "JSON_SET",
    "JSON_REMOVE",
    "JSON_STRIP_NULLS",
    "JSON_ARRAY_APPEND",
    "JSON_ARRAY_INSERT",
    "JSON_FLATTEN",
    "JSON_KEYS",
    "JSON_QUERY_ARRAY",
    "JSON_EXTRACT_ARRAY",
    "JSON_VALUE_ARRAY",
    "JSON_EXTRACT_STRING_ARRAY",
];
/// The JSON functions that write JSON rather than read it.
const JSON_WRITING_FUNCTIONS: &[&str] = &[
    "TO_JSON",
    "TO_JSON_STRING",
    "JSON_OBJECT",
    "JSON_ARRAY",
    "JSON_SET",
    "JSON_REMOVE",
    "JSON_STRIP_NULLS",
    "JSON_ARRAY_APPEND",
    "JSON_ARRAY_INSERT",
];
/// The JSON types `json_type` names a number by.
const NUMBER_TYPES: &str = "('BIGINT', 'UBIGINT', 'DOUBLE')";
/// JSON's null, as DuckDB JSON.
const JSON_NULL: &str = "CAST('null' AS JSON)";
/// Quote dotted or escaped keys, lowercasing only Unicode escapes, never literal backslashes followed by `u` and digits.
const KEY_PART: &str = concat!(
    r#"CASE WHEN regexp_matches(key, '[."\\\x00-\x1f\x{2028}\x{2029}]') THEN "#,
    r"replace(replace(array_to_string(list_transform(regexp_extract_all(CAST(to_json(key) AS VARCHAR), ",
    r"'\\u....|\\.|[^\\]+'), lambda c: IF(starts_with(c, '\u'), lower(c), c)), ''), ",
    r"chr(8232), '\u2028'), chr(8233), '\u2029') ELSE key END"
);

/// How a JSON function's result may hold text BigQuery writes otherwise.
pub(crate) enum JsonText<'a> {
    /// JSON text DuckDB wrote as `sql`: BigQuery's own where `clean`, every part of it read from values known to be written alike; `more` is a further condition under which BigQuery's text differs.
    Written {
        sql: &'a str,
        clean: bool,
        more: Option<String>,
    },
    /// STRING `text` DuckDB read as JSON, which BigQuery reads leniently and keeps as written.
    Read(&'a Emitted),
}

/// `result` of a JSON function `construct` names, behind the one check every JSON function shares: it raises the `json_text_form` divergence where DuckDB's text of the JSON differs from BigQuery's, and is no check where the inputs are known to be written alike.
pub(crate) fn json_form(
    text: JsonText<'_>,
    (result, data_type): (String, BigqueryType),
    construct: &str,
    site: Site<'_>,
) -> Emitted {
    let message =
        format!("{JSON_TEXT_FORM_DIVERGENCE}: {construct} of JSON DuckDB writes otherwise");
    match text {
        JsonText::Written { sql, clean, more } => {
            let mut raises: Vec<String> = Vec::new();
            if !clean {
                raises.push(format!(
                    "regexp_matches(regexp_replace({sql}, {}, '', 'g'), {})",
                    quoted_text(JSON_PLAIN_STRING_PATTERN),
                    quoted_text(JSON_REWRITTEN_PATTERN)
                ));
            }
            raises.extend(more);
            if raises.is_empty() {
                return typed(result, data_type);
            }
            site.log.divergence(JSON_TEXT_FORM_DIVERGENCE, construct);
            let condition = match raises.len() {
                1 => raises.remove(0),
                _ => format!("({})", raises.join(" OR ")),
            };
            guarded(
                vec![(Some(vec![condition]), &message)],
                result,
                data_type,
                false,
            )
        }
        JsonText::Read(value) => {
            if is_null(value) {
                return null_of(data_type);
            }
            if let Some(Constant::Text(text)) = &value.constant
                && !starts_value(text)
            {
                return null_of(data_type);
            }
            site.log.divergence(JSON_TEXT_FORM_DIVERGENCE, construct);
            let x = &value.sql;
            typed(
                format!(
                    "(CASE WHEN NOT json_valid({x}) AND NOT regexp_matches({x}, {}) THEN NULL \
                     WHEN NOT json_valid({x}) OR regexp_replace({x}, {}, {}, 'g') <> json({x}) THEN error({}) \
                     ELSE {result} END)",
                    quoted_text(JSON_VALUE_START),
                    quoted_text(JSON_SPACE_PATTERN),
                    quoted_text(JSON_SPACE_REPLACEMENT),
                    quoted_text(&message)
                ),
                data_type,
            )
        }
    }
}

/// Whether text starts like a JSON value, as BigQuery's lenient reader needs to find one.
fn starts_value(text: &str) -> bool {
    text.trim_start_matches([' ', '\t', '\n', '\r'])
        .starts_with(|first: char| {
            first == '-' || first.is_ascii_digit() || "{[\"tfn".contains(first)
        })
}

/// A JSON literal or a constant STRING cast to JSON: its canonical text, folded now; text BigQuery reads as no JSON is refused, as BigQuery rejects the statement.
pub(crate) fn json_literal(text: &str) -> Result<Emitted, Refusal> {
    let (canonical, _) = canonical_json(text).map_err(|reason| {
        outside_function(
            "JSON",
            format!("BigQuery rejects the JSON literal: {reason}"),
        )
    })?;
    Ok(Emitted {
        sql: format!("CAST({} AS JSON)", quoted_text(&canonical)),
        data_type: BigqueryType::Json,
        constant: Some(Constant::Json(canonical)),
    })
}

/// Whether DuckDB writes the JSON of `value` as BigQuery does wherever it embeds it.
fn written_alike(value: &Emitted) -> bool {
    use BigqueryType::{
        ArrayBool, ArrayBytes, ArrayDate, ArrayInt64, Bool, Bytes, Date, Int64, Null,
    };
    match (&value.constant, value.data_type) {
        (Some(Constant::Null), _) => true,
        (Some(Constant::Json(text)), _) => {
            canonical_json(text).is_ok_and(|(_, rewritten)| !rewritten)
        }
        (Some(Constant::Text(text)), _) => !text.contains(|character: char| {
            u32::from(character) < JSON_FIRST_PRINTABLE
                && !"\u{08}\u{0C}\n\r\t".contains(character)
                && (u32::from(character) % HEX_BASE) > LAST_DECIMAL_DIGIT
        }),
        (Some(Constant::Float(number)), _) => {
            number.is_finite() && !double_json(*number).contains('e')
        }
        (
            _,
            Int64 | Bool | Date | Bytes | Null | ArrayInt64 | ArrayBool | ArrayDate | ArrayBytes,
        ) => true,
        _ => false,
    }
}

/// `value` as a DuckDB value its JSON functions write as BigQuery's TO_JSON does, but for the parts [`json_form`] checks: a number, a string, a BOOL or a DATE as itself, BYTES as base64, JSON as itself; with `stringify`, an INT64 beyond 2^53 as its digits in a string.
fn embedded(value: &Emitted, stringify: bool, name: &str) -> Result<String, Refusal> {
    use BigqueryType::{
        ArrayBool, ArrayBytes, ArrayDate, ArrayFloat64, ArrayInt64, ArrayString, Bool, Bytes, Date,
        Float64, Int64, Json, Null, String,
    };
    let x = &value.sql;
    let wide = |x: &str| {
        format!(
            "CASE WHEN {x} BETWEEN -{JSON_EXACT_INTEGER} AND {JSON_EXACT_INTEGER} THEN to_json({x}) ELSE to_json(CAST({x} AS VARCHAR)) END"
        )
    };
    Ok(match value.data_type {
        Null => "NULL".to_owned(),
        Int64 if stringify => match value.constant {
            Some(Constant::Int(number))
                if number.unsigned_abs() > JSON_EXACT_INTEGER.unsigned_abs() =>
            {
                format!("to_json({})", quoted_text(&number.to_string()))
            }
            Some(_) => x.clone(),
            None => format!("({})", wide(x)),
        },
        ArrayInt64 if stringify => format!("list_transform({x}, lambda e: {})", wide("e")),
        Int64 | Float64 | String | Bool | Date | Json | ArrayInt64 | ArrayFloat64 | ArrayString
        | ArrayBool | ArrayDate => x.clone(),
        Bytes => format!("to_base64({x})"),
        ArrayBytes => format!("list_transform({x}, lambda e: to_base64(e))"),
        other => {
            return Err(outside_function(
                name,
                format!("no rule writes a {} as JSON", other.name()),
            ));
        }
    })
}

/// `value` as JSON, JSON's null where it is NULL.
fn json_of(value: &Emitted, stringify: bool, name: &str) -> Result<String, Refusal> {
    if is_null(value) {
        return Ok(JSON_NULL.to_owned());
    }
    let embedded = embedded(value, stringify, name)?;
    let json = match value.data_type {
        BigqueryType::Json => embedded,
        _ => format!("to_json({embedded})"),
    };
    Ok(match value.constant.is_some() {
        true => json,
        false => format!("coalesce({json}, {JSON_NULL})"),
    })
}

/// A JSONPath BigQuery reads: keys and array positions after `$`.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    Key(String),
    Index(u64),
}

/// The steps of a known JSONPath; `legacy` reads JSON_EXTRACT's `['key']` and refuses JSON_QUERY's `."key"`.
fn json_path(name: &str, path: &Emitted, legacy: bool) -> Result<Vec<Step>, Refusal> {
    let refused = |reason: &str| Err(outside_function(name, reason.to_owned()));
    let Some(Constant::Text(text)) = &path.constant else {
        return refused("no rule reads a JSONPath known only when the query runs");
    };
    let Some(mut rest) = text.strip_prefix('$') else {
        return refused("a JSONPath starts with $");
    };
    let mut steps: Vec<Step> = Vec::new();
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix(".\"").filter(|_| !legacy) {
            let Some((key, tail)) = after.split_once('"') else {
                return refused("a quoted JSONPath key ends with a quote");
            };
            steps.push(Step::Key(key.to_owned()));
            rest = tail;
        } else if let Some(after) = rest.strip_prefix('.') {
            let end = after
                .find(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
                .unwrap_or(after.len());
            if end == 0 {
                return refused("no rule reads this JSONPath key");
            }
            steps.push(Step::Key(after[..end].to_owned()));
            rest = &after[end..];
        } else if let Some(after) = rest.strip_prefix("['").filter(|_| legacy) {
            let Some((key, tail)) = after.split_once("']") else {
                return refused("a JSONPath key in brackets ends with ']");
            };
            steps.push(Step::Key(key.to_owned()));
            rest = tail;
        } else if let Some(after) = rest.strip_prefix('[') {
            let Some((digits, tail)) = after.split_once(']') else {
                return refused("a JSONPath position ends with ]");
            };
            let Ok(index) = digits.parse::<u64>() else {
                return refused("no rule reads this JSONPath position");
            };
            steps.push(Step::Index(index));
            rest = tail;
        } else {
            return refused("no rule reads this JSONPath");
        }
    }
    if steps.iter().any(
        |step| matches!(step, Step::Key(key) if key.is_empty() || key.contains(['"', '\\', '\''])),
    ) {
        return refused(
            "no rule reads a JSONPath key that is empty or holds a quote or a backslash",
        );
    }
    Ok(steps)
}

/// The DuckDB JSONPath of `steps`.
fn duckdb_path(steps: &[Step]) -> String {
    let mut path = String::from("$");
    for step in steps {
        match step {
            Step::Key(key)
                if key.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
                    && key
                        .chars()
                        .all(|character| character.is_ascii_alphanumeric() || character == '_') =>
            {
                path.push_str(&format!(".{key}"));
            }
            Step::Key(key) => path.push_str(&format!(".\"{key}\"")),
            Step::Index(index) => path.push_str(&format!("[{index}]")),
        }
    }
    path
}

/// A call of a JSON function, `None` for another function; `STRING` is one only of a JSON value.
pub(crate) fn json_call(
    name: &str,
    arguments: &[Value],
    safe: bool,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    if !JSON_FUNCTIONS.contains(&name) {
        return None;
    }
    let (positional, named) = split(arguments);
    let values = match positional
        .iter()
        .map(|argument| expression(argument, site))
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(values) => values,
        Err(refusal) => return Some(Err(refusal)),
    };
    if name == STRING_NAME
        && values
            .first()
            .is_none_or(|value| value.data_type != BigqueryType::Json)
    {
        return None;
    }
    if safe {
        return Some(Err(outside_function(
            name,
            format!("no rule converts SAFE.{name}"),
        )));
    }
    let _rule = site.log.rule(JSON_RULE);
    Some(json_function(name, &values, &named, site))
}

/// A call's positional arguments and its named ones, by name.
fn split(arguments: &[Value]) -> (Vec<&Value>, Vec<(String, &Value)>) {
    let mut positional: Vec<&Value> = Vec::new();
    let mut named: Vec<(String, &Value)> = Vec::new();
    for argument in arguments {
        match node_kind(argument) {
            Some(("named_argument", payload)) => {
                let name = payload
                    .get("name")
                    .and_then(|name| name.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                named.push((name, payload.get("value").unwrap_or(&Value::Null)));
            }
            _ => positional.push(argument),
        }
    }
    (positional, named)
}

/// The known value of the named argument `option` of the call, `default` where it is absent; another named argument, or one known only when the query runs, is refused.
fn option(
    name: &str,
    (named, allowed): (&[(String, &Value)], &[&str]),
    option: &str,
    site: Site<'_>,
) -> Result<Option<Constant>, Refusal> {
    if let Some((other, _)) = named
        .iter()
        .find(|(other, _)| !allowed.contains(&other.as_str()))
    {
        return Err(outside_function(
            name,
            format!("no rule converts {name}'s argument {other}"),
        ));
    }
    let Some((_, node)) = named.iter().find(|(other, _)| other == option) else {
        return Ok(None);
    };
    let value = expression(node, site)?;
    match value.constant {
        Some(constant) if constant != Constant::Null => Ok(Some(constant)),
        _ => Err(outside_function(
            name,
            format!("no rule reads a {option} known only when the query runs"),
        )),
    }
}

/// A known BOOL option, `default` where absent.
fn flag_option(
    name: &str,
    (named, allowed): (&[(String, &Value)], &[&str]),
    (option_name, default): (&str, bool),
    site: Site<'_>,
) -> Result<bool, Refusal> {
    match option(name, (named, allowed), option_name, site)? {
        None => Ok(default),
        Some(Constant::Bool(value)) => Ok(value),
        Some(_) => Err(outside_function(name, format!("{option_name} is a BOOL"))),
    }
}

/// The construct a JSON function's divergence names.
fn construct(name: &str) -> String {
    format!("fn:{name}")
}

/// A JSON function of `values`: one writing JSON, or one reading JSON or text.
fn json_function(
    name: &str,
    values: &[Emitted],
    named: &[(String, &Value)],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    match JSON_WRITING_FUNCTIONS.contains(&name) {
        true => json_writing(name, values, named, site),
        false => json_reading(name, values, named, site),
    }
}

/// The refusal of a JSON function of arguments no rule converts.
fn arity(name: &str, values: &[Emitted]) -> Result<Emitted, Refusal> {
    Err(outside_function(
        name,
        format!(
            "no rule converts {name} of {}",
            values
                .iter()
                .map(|value| value.data_type.name())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    ))
}

/// A JSON function reading JSON or text: a JSONPath extraction, JSON_TYPE, a conversion from JSON, or PARSE_JSON.
fn json_reading(
    name: &str,
    values: &[Emitted],
    named: &[(String, &Value)],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    use BigqueryType::{Json, Null, String};
    let construct = construct(name);
    let no_options = |allowed: &[&str]| option(name, (named, allowed), "", site).map(|_| ());
    match (name, values) {
        ("JSON_QUERY" | "JSON_EXTRACT", [x, path])
            if matches!(x.data_type, Json | String | Null) =>
        {
            no_options(&[])?;
            let steps = json_path(name, path, name == JSON_EXTRACT_NAME)?;
            Ok(extracted(x, (&steps, false), &construct, site))
        }
        ("JSON_VALUE" | "JSON_EXTRACT_SCALAR", [x])
            if matches!(x.data_type, Json | String | Null) =>
        {
            no_options(&[])?;
            Ok(extracted(x, (&[], true), &construct, site))
        }
        ("JSON_VALUE" | "JSON_EXTRACT_SCALAR", [x, path])
            if matches!(x.data_type, Json | String | Null) =>
        {
            no_options(&[])?;
            let steps = json_path(name, path, name == JSON_EXTRACT_SCALAR_NAME)?;
            Ok(extracted(x, (&steps, true), &construct, site))
        }
        ("JSON_QUERY" | "JSON_EXTRACT", [x]) if matches!(x.data_type, Json | String | Null) => {
            no_options(&[])?;
            Ok(extracted(x, (&[], false), &construct, site))
        }
        (
            "JSON_QUERY_ARRAY"
            | "JSON_EXTRACT_ARRAY"
            | "JSON_VALUE_ARRAY"
            | "JSON_EXTRACT_STRING_ARRAY",
            [x, path @ ..],
        ) if matches!(x.data_type, Json | String | Null) && path.len() <= 1 => {
            no_options(&[])?;
            let legacy = name.starts_with("JSON_EXTRACT");
            let steps = match path {
                [path] => json_path(name, path, legacy)?,
                _ => Vec::new(),
            };
            let scalar = matches!(name, "JSON_VALUE_ARRAY" | "JSON_EXTRACT_STRING_ARRAY");
            Ok(extracted_array(x, (&steps, scalar), &construct, site))
        }
        ("JSON_KEYS", [x, depth @ ..])
            if matches!(x.data_type, Json | Null) && depth.len() <= 1 =>
        {
            no_options(&[])?;
            json_keys(x, depth.first())
        }
        ("JSON_FLATTEN", [x]) if matches!(x.data_type, Json | Null) => {
            no_options(&[])?;
            if is_null(x) {
                return Ok(null_of(BigqueryType::ArrayJson));
            }
            let s = &x.sql;
            let result = format!(
                "(CASE WHEN {s} IS NOT NULL THEN ARRAY(SELECT value FROM json_tree({s}) \
                 WHERE type <> 'ARRAY' AND NOT contains(fullkey, '.') ORDER BY id) END)"
            );
            Ok(json_form(
                JsonText::Written {
                    sql: &format!("json_extract({s}, '$')"),
                    clean: written_alike(x),
                    more: None,
                },
                (result, BigqueryType::ArrayJson),
                &construct,
                site,
            ))
        }
        ("JSON_TYPE", [x]) if matches!(x.data_type, Json | Null) => {
            no_options(&[])?;
            Ok(json_type_name(x))
        }
        ("INT64" | "FLOAT64" | "BOOL" | "STRING", [x]) if matches!(x.data_type, Json | Null) => {
            if name == FLOAT64_NAME {
                match option(
                    name,
                    (named, &["wide_number_mode"]),
                    "wide_number_mode",
                    site,
                )? {
                    None => {}
                    Some(Constant::Text(mode)) if mode == ROUND_WIDE_NUMBERS => {}
                    Some(_) => {
                        return Err(outside_function(
                            name,
                            "no rule converts FLOAT64 with a wide_number_mode other than 'round'"
                                .to_owned(),
                        ));
                    }
                }
            } else {
                no_options(&[])?;
            }
            Ok(json_read(name, x))
        }
        ("LAX_INT64" | "LAX_FLOAT64" | "LAX_BOOL" | "LAX_STRING", [x])
            if matches!(x.data_type, Json | Null) =>
        {
            no_options(&[])?;
            Ok(lax_read(name, x, &construct, site))
        }
        ("PARSE_JSON", [x]) if matches!(x.data_type, String | Null) => {
            let exact = match option(
                name,
                (named, &["wide_number_mode"]),
                "wide_number_mode",
                site,
            )? {
                None => true,
                Some(Constant::Text(mode)) if mode == EXACT_WIDE_NUMBERS => true,
                Some(Constant::Text(mode)) if mode == ROUND_WIDE_NUMBERS => false,
                Some(_) => return arity(name, values),
            };
            Ok(parsed(x, exact, &construct, site))
        }
        _ => arity(name, values),
    }
}

/// Strict JSON_KEYS follows object edges only, quoting each key before joining the path.
fn json_keys(x: &Emitted, depth: Option<&Emitted>) -> Result<Emitted, Refusal> {
    let limit = match depth {
        None => String::new(),
        Some(depth) => match depth.constant {
            Some(Constant::Int(n)) if n > 0 => format!(" AND t.depth < {n}"),
            _ => {
                return Err(outside_function(
                    "JSON_KEYS",
                    "expected a positive constant max_depth".to_owned(),
                ));
            }
        },
    };
    if is_null(x) {
        return Ok(null_of(BigqueryType::ArrayString));
    }
    let s = &x.sql;
    Ok(typed(
        format!(
            "(CASE WHEN {s} IS NOT NULL THEN ARRAY(SELECT DISTINCT path FROM (WITH RECURSIVE nodes AS (\
             SELECT id, parent, type, {KEY_PART} AS part FROM json_tree({s})), \
             paths(id, type, path, depth) AS (SELECT id, type, '', 0 FROM nodes WHERE parent IS NULL \
             UNION ALL SELECT n.id, n.type, IF(t.path = '', n.part, t.path || '.' || n.part), t.depth + 1 \
             FROM paths t JOIN nodes n ON n.parent = t.id WHERE t.type = 'OBJECT'{limit}) \
             SELECT path FROM paths WHERE depth > 0) AS keys ORDER BY path) END)"
        ),
        BigqueryType::ArrayString,
    ))
}

/// Prune empty object members until stable, keeping array positions and treating quoted strings as indivisible tokens.
fn prune_objects(stripped: &str) -> String {
    let tokens = quoted_text(&format!(r#"{JSON_STRING_PATTERN}|:\{{\}}|[^":]+|:"#));
    format!(
        "(SELECT IF(v = '{{}}', {JSON_NULL}, v) FROM (WITH RECURSIVE stripped(v, prev) AS (\
         SELECT {stripped}, CAST(NULL AS JSON) UNION ALL \
         SELECT json_strip_nulls(array_to_string(list_transform(regexp_extract_all(v, {tokens}), \
         lambda tok: IF(tok = ':{{}}', ':null', tok)), '')), v FROM stripped \
         WHERE v IS DISTINCT FROM prev AND contains(v, ':{{}}')) \
         SELECT v FROM stripped WHERE v = prev OR NOT contains(v, ':{{}}')))"
    )
}

/// A JSON function writing JSON: TO_JSON, TO_JSON_STRING, a JSON constructor, or an edit of JSON.
fn json_writing(
    name: &str,
    values: &[Emitted],
    named: &[(String, &Value)],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    use BigqueryType::{Json, Null};
    let construct = construct(name);
    let no_options = |allowed: &[&str]| option(name, (named, allowed), "", site).map(|_| ());
    match (name, values) {
        ("TO_JSON", [x]) => {
            let stringify = flag_option(
                name,
                (named, &["stringify_wide_numbers"]),
                ("stringify_wide_numbers", false),
                site,
            )?;
            if is_null(x) {
                return Ok(json_constant("null"));
            }
            let sql = json_of(x, stringify, name)?;
            Ok(json_form(
                JsonText::Written {
                    sql: &sql,
                    clean: written_alike(x),
                    more: None,
                },
                (sql.clone(), Json),
                &construct,
                site,
            ))
        }
        ("TO_JSON_STRING", [x]) => {
            no_options(&[])?;
            json_string(x, false, &construct, site)
        }
        ("TO_JSON_STRING", [x, pretty]) => {
            no_options(&[])?;
            match pretty.constant {
                Some(Constant::Bool(pretty)) => json_string(x, pretty, &construct, site),
                _ => Err(outside_function(
                    name,
                    "no rule reads a pretty_print known only when the query runs".to_owned(),
                )),
            }
        }
        ("JSON_OBJECT", pairs) if pairs.len() % 2 == 0 => {
            no_options(&[])?;
            json_object(pairs, &construct, site)
        }
        ("JSON_ARRAY", items) => {
            no_options(&[])?;
            if items.is_empty() {
                return Ok(json_constant("[]"));
            }
            let parts: Vec<std::string::String> = items
                .iter()
                .map(|item| embedded(item, false, name))
                .collect::<Result<_, _>>()?;
            let sql = format!("json_array({})", parts.join(", "));
            Ok(json_form(
                JsonText::Written {
                    sql: &sql,
                    clean: items.iter().all(written_alike),
                    more: None,
                },
                (sql.clone(), Json),
                &construct,
                site,
            ))
        }
        ("JSON_SET", [x, rest @ ..])
            if matches!(x.data_type, Json | Null) && !rest.is_empty() && rest.len() % 2 == 0 =>
        {
            let create = flag_option(
                name,
                (named, &["create_if_missing"]),
                ("create_if_missing", true),
                site,
            )?;
            json_set(x, (rest, create), &construct, site)
        }
        ("JSON_REMOVE", [x, paths @ ..])
            if matches!(x.data_type, Json | Null) && !paths.is_empty() =>
        {
            no_options(&[])?;
            let mut sql = x.sql.clone();
            for path in paths {
                let steps = json_path(name, path, false)?;
                if steps.is_empty() {
                    return Err(outside_function(
                        name,
                        "BigQuery rejects the JSONPath '$' here".to_owned(),
                    ));
                }
                sql = format!("json_remove({sql}, {})", quoted_text(&duckdb_path(&steps)));
            }
            Ok(json_form(
                JsonText::Written {
                    sql: &sql,
                    clean: written_alike(x),
                    more: None,
                },
                (sql.clone(), Json),
                &construct,
                site,
            ))
        }
        ("JSON_STRIP_NULLS", [x]) if matches!(x.data_type, Json | Null) => {
            let allowed = ["include_arrays", "remove_empty"];
            let arrays = flag_option(name, (named, &allowed), ("include_arrays", true), site)?;
            let prune = flag_option(name, (named, &allowed), ("remove_empty", false), site)?;
            let stripped = format!("json_strip_nulls({})", x.sql);
            let sql = match (arrays, prune) {
                (true, true) => {
                    return Err(outside_function(
                        name,
                        "no rule converts JSON_STRIP_NULLS with remove_empty on arrays".to_owned(),
                    ));
                }
                (false, true) => prune_objects(&stripped),
                (true, false) => format!(
                    "CAST(regexp_replace({stripped}, {}, {}, 'g') AS JSON)",
                    quoted_text(JSON_ARRAY_NULLS_PATTERN),
                    quoted_text(JSON_ARRAY_NULLS_REPLACEMENT)
                ),
                (false, false) => stripped,
            };
            Ok(json_form(
                JsonText::Written {
                    sql: &sql,
                    clean: written_alike(x),
                    more: None,
                },
                (sql.clone(), Json),
                &construct,
                site,
            ))
        }
        ("JSON_ARRAY_APPEND" | "JSON_ARRAY_INSERT", [x, path, value])
            if matches!(x.data_type, Json | Null) =>
        {
            let each = match name {
                "JSON_ARRAY_APPEND" => "append_each_element",
                _ => "insert_each_element",
            };
            let each = flag_option(name, (named, &[each]), (each, true), site)?;
            if each && value.data_type.array_element().is_some() {
                return Err(outside_function(
                    name,
                    format!("no rule converts {name} of each element of an ARRAY"),
                ));
            }
            let steps = json_path(name, path, false)?;
            array_edit((name, &construct), x, (&steps, value), site)
        }
        _ => arity(name, values),
    }
}

/// JSON known now, as its canonical text.
fn json_constant(text: &str) -> Emitted {
    Emitted {
        sql: format!("CAST({} AS JSON)", quoted_text(text)),
        data_type: BigqueryType::Json,
        constant: Some(Constant::Json(text.to_owned())),
    }
}

/// JSON_QUERY or JSON_EXTRACT of `x` at `steps`, or with `scalar` JSON_VALUE or JSON_EXTRACT_SCALAR: JSON from JSON, STRING from a STRING BigQuery reads leniently, SQL NULL where it selects a JSON null.
fn extracted(
    x: &Emitted,
    (steps, scalar): (&[Step], bool),
    construct: &str,
    site: Site<'_>,
) -> Emitted {
    let data_type = match (x.data_type, scalar) {
        (BigqueryType::Json, false) => BigqueryType::Json,
        _ => BigqueryType::String,
    };
    if is_null(x) {
        return null_of(data_type);
    }
    let path = quoted_text(&duckdb_path(steps));
    let found = match (scalar, steps.is_empty(), x.data_type) {
        (true, _, _) => format!("json_value({}, {path})", x.sql),
        (false, true, BigqueryType::Json) => x.sql.clone(),
        (false, _, _) => format!("json_extract({}, {path})", x.sql),
    };
    let result = match (scalar, x.data_type) {
        (true, _) => format!("({found} ->> '$')"),
        (false, BigqueryType::Json) => found.clone(),
        (false, _) => format!("NULLIF(CAST({found} AS VARCHAR), 'null')"),
    };
    let text = match x.data_type {
        BigqueryType::Json => JsonText::Written {
            sql: &found,
            clean: written_alike(x),
            more: None,
        },
        _ => JsonText::Read(x),
    };
    json_form(text, (result, data_type), construct, site)
}

/// JSON_QUERY_ARRAY or JSON_EXTRACT_ARRAY of `x` at `steps`, the elements of the array there, or with `scalar` JSON_VALUE_ARRAY or JSON_EXTRACT_STRING_ARRAY, their values as STRING, NULL where one is an object or an array; NULL where there is no array.
fn extracted_array(
    x: &Emitted,
    (steps, scalar): (&[Step], bool),
    construct: &str,
    site: Site<'_>,
) -> Emitted {
    let data_type = match (x.data_type, scalar) {
        (BigqueryType::Json, false) => BigqueryType::ArrayJson,
        _ => BigqueryType::ArrayString,
    };
    if is_null(x) {
        return null_of(data_type);
    }
    let path = duckdb_path(steps);
    let (array, every) = (quoted_text(&path), quoted_text(&format!("{path}[*]")));
    let s = &x.sql;
    let elements = match (scalar, x.data_type) {
        (true, _) => format!("json_extract_string({s}, {every})"),
        (false, BigqueryType::Json) => format!("json_extract({s}, {every})"),
        (false, _) => format!("CAST(json_extract({s}, {every}) AS VARCHAR[])"),
    };
    let scalars = match scalar {
        true => format!(" AND NOT list_has_any(json_type({s}, {every}), ['OBJECT', 'ARRAY'])"),
        false => std::string::String::new(),
    };
    let result =
        format!("(CASE WHEN json_type({s}, {array}) = 'ARRAY'{scalars} THEN {elements} END)");
    let found = format!("json_extract({s}, {array})");
    let text = match x.data_type {
        BigqueryType::Json => JsonText::Written {
            sql: &found,
            clean: written_alike(x),
            more: None,
        },
        _ => JsonText::Read(x),
    };
    json_form(text, (result, data_type), construct, site)
}

/// JSON_TYPE: the name BigQuery gives the JSON value's type.
fn json_type_name(x: &Emitted) -> Emitted {
    if is_null(x) {
        return null_of(BigqueryType::String);
    }
    if let Some(Constant::Json(text)) = &x.constant {
        let name = match text.chars().next() {
            Some('{') => "object",
            Some('[') => "array",
            Some('"') => "string",
            Some('t' | 'f') => "boolean",
            Some('n') => "null",
            _ => "number",
        };
        return crate::bigquery::conversion::_helpers::expressions::literals::text_value(name);
    }
    let x = &x.sql;
    typed(
        format!(
            "(CASE WHEN json_type({x}) IN {NUMBER_TYPES} THEN 'number' WHEN json_type({x}) = 'VARCHAR' THEN 'string' ELSE lower(json_type({x})) END)"
        ),
        BigqueryType::String,
    )
}

/// INT64, FLOAT64, BOOL or STRING of JSON: its value, raising where it is JSON of another type or a number INT64 does not hold.
fn json_read(name: &str, value: &Emitted) -> Emitted {
    let (data_type, kind, invalid, result) = {
        let x = &value.sql;
        match name {
            "INT64" => (
                BigqueryType::Int64,
                "an integer",
                format!(
                    "json_type({x}) NOT IN {NUMBER_TYPES} OR TRY_CAST({x} AS BIGINT) IS DISTINCT FROM CAST({x} AS DOUBLE)"
                ),
                format!("CAST({x} AS BIGINT)"),
            ),
            "FLOAT64" => (
                BigqueryType::Float64,
                "a number",
                format!("json_type({x}) NOT IN {NUMBER_TYPES}"),
                format!("CAST({x} AS DOUBLE)"),
            ),
            "BOOL" => (
                BigqueryType::Bool,
                "a boolean",
                format!("json_type({x}) <> 'BOOLEAN'"),
                format!("CAST({x} AS BOOLEAN)"),
            ),
            _ => (
                BigqueryType::String,
                "a string",
                format!("json_type({x}) <> 'VARCHAR'"),
                format!("({x} ->> '$')"),
            ),
        }
    };
    if is_null(value) {
        return null_of(data_type);
    }
    let message = format!("{JSON_READ_ERROR} {kind}");
    guarded(
        vec![(Some(vec![invalid]), &message)],
        result,
        data_type,
        false,
    )
}

/// LAX_INT64, LAX_FLOAT64, LAX_BOOL or LAX_STRING of JSON: its value read loosely, NULL where BigQuery reads none.
fn lax_read(name: &str, value: &Emitted, construct: &str, site: Site<'_>) -> Emitted {
    let data_type = match name {
        "LAX_INT64" => BigqueryType::Int64,
        "LAX_FLOAT64" => BigqueryType::Float64,
        "LAX_BOOL" => BigqueryType::Bool,
        _ => BigqueryType::String,
    };
    if is_null(value) {
        return null_of(data_type);
    }
    let x = &value.sql;
    let text = format!("({x} ->> '$')");
    let is = |kind: &str| format!("json_type({x}) = '{kind}'");
    let numbers = format!("json_type({x}) IN {NUMBER_TYPES}");
    let (branches, raise): (Vec<(String, String)>, Option<String>) = match name {
        "LAX_INT64" => (
            vec![
                (
                    is("BOOLEAN"),
                    format!("CAST(CAST({x} AS BOOLEAN) AS BIGINT)"),
                ),
                (
                    is("DOUBLE"),
                    format!("TRY_CAST(round(CAST({x} AS DOUBLE)) AS BIGINT)"),
                ),
                (numbers, format!("TRY_CAST({x} AS BIGINT)")),
                (
                    is("VARCHAR"),
                    format!(
                        "TRY_CAST(round(TRY_CAST(regexp_extract({text}, {}, 1) AS DECIMAL(38, 18))) AS BIGINT)",
                        quoted_text(LAX_DECIMAL_TEXT)
                    ),
                ),
            ],
            Some(format!(
                "{} AND regexp_matches({text}, {})",
                is("VARCHAR"),
                quoted_text(LAX_EXPONENT_TEXT)
            )),
        ),
        "LAX_FLOAT64" => (
            vec![
                (numbers, format!("CAST({x} AS DOUBLE)")),
                (
                    is("VARCHAR"),
                    format!(
                        "TRY_CAST(regexp_extract({text}, {}, 1) AS DOUBLE)",
                        quoted_text(LAX_FLOAT_TEXT)
                    ),
                ),
            ],
            Some(format!(
                "{} AND regexp_matches({text}, {})",
                is("VARCHAR"),
                quoted_text(LAX_HEX_TEXT)
            )),
        ),
        "LAX_BOOL" => (
            vec![
                (is("BOOLEAN"), format!("CAST({x} AS BOOLEAN)")),
                (numbers, format!("CAST({x} AS DOUBLE) <> 0")),
                (
                    is("VARCHAR"),
                    format!("CASE lower({text}) WHEN 'true' THEN TRUE WHEN 'false' THEN FALSE END"),
                ),
            ],
            None,
        ),
        _ => (
            vec![
                (is("VARCHAR"), text.clone()),
                (
                    is("DOUBLE"),
                    float_text_sql(&format!("(CAST({x} AS DOUBLE) + 0.0)"), false),
                ),
                (
                    format!("json_type({x}) IN ('BOOLEAN', 'BIGINT', 'UBIGINT')"),
                    format!("CAST({x} AS VARCHAR)"),
                ),
            ],
            None,
        ),
    };
    let whens: Vec<String> = branches
        .iter()
        .map(|(condition, result)| format!("WHEN {condition} THEN {result}"))
        .collect();
    let result = format!("(CASE {} END)", whens.join(" "));
    match raise {
        Some(raise) => json_form(
            JsonText::Written {
                sql: x,
                clean: true,
                more: Some(raise),
            },
            (result, data_type),
            construct,
            site,
        ),
        None => typed(result, data_type),
    }
}

/// PARSE_JSON of STRING `x`: DuckDB's reading, its keys sorted; raising where BigQuery rejects text DuckDB reads, and the `json_text_form` divergence where it keeps another of duplicate keys or, with `exact`, where a number may not keep its digits.
fn parsed(x: &Emitted, exact: bool, construct: &str, site: Site<'_>) -> Emitted {
    if is_null(x) {
        return null_of(BigqueryType::Json);
    }
    if let Some(Constant::Text(text)) = &x.constant
        && let Ok(literal) = json_literal(text)
        && let Some(Constant::Json(canonical)) = &literal.constant
        && !(exact && numbers_part(canonical).contains(['.', 'e']))
    {
        return literal;
    }
    let s = &x.sql;
    let read = format!("json({s})");
    let sql = format!("CAST(CAST({read} AS VARIANT) AS JSON)");
    let bare = format!(
        "regexp_replace({s}, {}, '\"\"', 'g')",
        quoted_text(JSON_STRING_PATTERN)
    );
    let mut more = vec![format!("length({read}) <> length({sql})")];
    if exact {
        more.push(format!(
            "regexp_matches({bare}, {}) AND regexp_replace({s}, {}, {}, 'g') <> {read}",
            quoted_text(JSON_WIDE_NUMBER_PATTERN),
            quoted_text(JSON_SPACE_PATTERN),
            quoted_text(JSON_SPACE_REPLACEMENT)
        ));
    }
    let checked = json_form(
        JsonText::Written {
            sql: &sql,
            clean: false,
            more: Some(more.join(" OR ")),
        },
        (sql.clone(), BigqueryType::Json),
        construct,
        site,
    );
    let lenient = format!(
        "regexp_matches({bare}, {})",
        quoted_text(JSON_LENIENT_PATTERN)
    );
    guarded(
        vec![(Some(vec![lenient]), JSON_LENIENT_ERROR)],
        checked.sql,
        BigqueryType::Json,
        false,
    )
}

/// Canonical JSON text without its strings, so only its numbers and words.
fn numbers_part(text: &str) -> std::string::String {
    let (mut out, mut quoted, mut escaped) = (std::string::String::new(), false, false);
    for character in text.chars() {
        match (quoted, escaped, character) {
            (true, true, _) => escaped = false,
            (true, false, '\\') => escaped = true,
            (_, false, '"') => quoted = !quoted,
            (false, _, other) => out.push(other),
            _ => {}
        }
    }
    out
}

/// TO_JSON_STRING: `x`'s JSON as text, with `pretty` indented by two spaces; an INT64 beyond 2^53 in a string.
fn json_string(
    x: &Emitted,
    pretty: bool,
    construct: &str,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    use crate::bigquery::conversion::_helpers::expressions::literals::text_value;
    use crate::bigquery::conversion::_helpers::support::json_text::write_text;
    use BigqueryType::{Bool, Bytes, Date, Float64, Int64, Json, Null, String};
    let quoted = |inner: &str| format!("'\"' || {inner} || '\"'");
    let s = &x.sql;
    let known = match &x.constant {
        Some(Constant::Null) => Some("null".to_owned()),
        Some(Constant::Int(number)) => Some(
            match number.unsigned_abs() > JSON_EXACT_INTEGER.unsigned_abs() {
                true => format!("\"{number}\""),
                false => number.to_string(),
            },
        ),
        Some(Constant::Float(number)) if !number.is_finite() => Some(format!(
            "\"{}\"",
            match number {
                number if number.is_nan() => "NaN",
                number if *number > 0.0 => "Infinity",
                _ => "-Infinity",
            }
        )),
        Some(Constant::Float(number)) => Some(float_string(*number)),
        Some(Constant::Bool(value)) => Some(value.to_string()),
        Some(Constant::Text(text)) => {
            let out = write_text(text);
            Some(
                out.replace('\u{2028}', "\\u2028")
                    .replace('\u{2029}', "\\u2029"),
            )
        }
        Some(Constant::Json(text)) if !pretty => Some(text.clone()),
        _ => None,
    };
    if let Some(known) = known {
        return Ok(text_value(&known));
    }
    let (sql, checked): (std::string::String, Option<std::string::String>) = match x.data_type {
        Json if pretty => {
            let printed = format!("json_pretty({s})");
            let checked = json_form(
                JsonText::Written {
                    sql: &printed,
                    clean: written_alike(x),
                    more: Some(format!("contains(CAST({s} AS VARCHAR), '    ')")),
                },
                (format!("replace({printed}, '    ', '  ')"), String),
                construct,
                site,
            );
            (checked.sql, None)
        }
        Json => (format!("CAST({s} AS VARCHAR)"), None),
        Int64 => (
            format!(
                "(CASE WHEN {s} BETWEEN -{JSON_EXACT_INTEGER} AND {JSON_EXACT_INTEGER} THEN CAST({s} AS VARCHAR) ELSE {} END)",
                quoted(&format!("CAST({s} AS VARCHAR)"))
            ),
            None,
        ),
        Float64 => (
            format!(
                "(CASE WHEN NOT isfinite({s}) THEN {} ELSE {} END)",
                quoted(&format!(
                    "CASE WHEN isnan({s}) THEN 'NaN' WHEN {s} > 0 THEN 'Infinity' ELSE '-Infinity' END"
                )),
                float_text_sql(s, false)
            ),
            None,
        ),
        Bool => (format!("CAST({s} AS VARCHAR)"), None),
        Date => (quoted(&format!("CAST({s} AS VARCHAR)")), None),
        Bytes => (quoted(&format!("to_base64({s})")), None),
        String => {
            let json = format!("to_json({s})");
            (
                format!(
                    "replace(replace(CAST({json} AS VARCHAR), chr(8232), '\\u2028'), chr(8233), '\\u2029')"
                ),
                Some(json),
            )
        }
        Null => ("'null'".to_owned(), None),
        other => {
            return Err(outside_function(
                "TO_JSON_STRING",
                format!("no rule writes a {} as JSON", other.name()),
            ));
        }
    };
    let sql = format!("coalesce({sql}, 'null')");
    Ok(match checked {
        Some(json) => json_form(
            JsonText::Written {
                sql: &json,
                clean: false,
                more: None,
            },
            (sql, String),
            construct,
            site,
        ),
        None => typed(sql, String),
    })
}

/// JSON_OBJECT of key and value pairs: keys known now are sorted and the first of duplicates kept now; otherwise DuckDB sorts them, raising the divergence where two keys are the same; a NULL key raises.
fn json_object(pairs: &[Emitted], construct: &str, site: Site<'_>) -> Result<Emitted, Refusal> {
    if pairs.is_empty() {
        return Ok(json_constant("{}"));
    }
    let mut entries: Vec<(&Emitted, &Emitted)> =
        pairs.chunks(2).map(|pair| (&pair[0], &pair[1])).collect();
    if let Some((key, _)) = entries
        .iter()
        .find(|(key, _)| !matches!(key.data_type, BigqueryType::String | BigqueryType::Null))
    {
        return Err(outside_function(
            "JSON_OBJECT",
            format!(
                "a JSON_OBJECT key is a STRING, not {}",
                key.data_type.name()
            ),
        ));
    }
    let known = |key: &Emitted| match &key.constant {
        Some(Constant::Text(text)) => Some(text.clone()),
        _ => None,
    };
    let all_known = entries.iter().all(|(key, _)| known(key).is_some());
    if all_known {
        entries.sort_by_key(|(key, _)| known(key).unwrap_or_default().into_bytes());
        entries.dedup_by_key(|(key, _)| known(key));
    }
    let parts: Vec<String> = entries
        .iter()
        .map(|(key, value)| {
            Ok(format!(
                "{}, {}",
                key.sql,
                embedded(value, false, "JSON_OBJECT")?
            ))
        })
        .collect::<Result<_, Refusal>>()?;
    let built = format!("json_object({})", parts.join(", "));
    let clean = entries
        .iter()
        .all(|(key, value)| written_alike(key) && written_alike(value));
    let (sql, more) = match all_known || entries.len() == 1 {
        true => (built, None),
        false => {
            let sorted = format!("CAST(CAST({built} AS VARIANT) AS JSON)");
            let more = format!("length({built}) <> length({sorted})");
            (sorted, Some(more))
        }
    };
    let checked = json_form(
        JsonText::Written {
            sql: &sql,
            clean,
            more,
        },
        (sql.clone(), BigqueryType::Json),
        construct,
        site,
    );
    let nulls: Vec<String> = entries
        .iter()
        .filter(|(key, _)| key.constant.is_none() || is_null(key))
        .map(|(key, _)| match is_null(key) {
            true => "TRUE".to_owned(),
            false => format!("{} IS NULL", key.sql),
        })
        .collect();
    Ok(match nulls.is_empty() {
        true => checked,
        false => guarded(
            vec![(Some(vec![nulls.join(" OR ")]), JSON_KEY_ERROR)],
            checked.sql,
            BigqueryType::Json,
            false,
        ),
    })
}

/// JSON_SET of path and value pairs: with `create`, a missing key of an object is added and the keys sorted, and a JSON null becomes an object first.
fn json_set(
    x: &Emitted,
    (rest, create): (&[Emitted], bool),
    construct: &str,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if is_null(x) {
        return Ok(null_of(BigqueryType::Json));
    }
    let mut sql = match (create, &x.constant) {
        (false, _) | (true, Some(Constant::Json(_)))
            if x.constant != Some(Constant::Json("null".to_owned())) =>
        {
            x.sql.clone()
        }
        (true, Some(_)) => "CAST('{}' AS JSON)".to_owned(),
        _ => format!(
            "(CASE WHEN json_type({0}) = 'NULL' THEN CAST('{{}}' AS JSON) ELSE {0} END)",
            x.sql
        ),
    };
    let mut clean = written_alike(x);
    for pair in rest.chunks(2) {
        let steps = json_path("JSON_SET", &pair[0], false)?;
        if create && (steps.len() > 1 || matches!(steps.last(), Some(Step::Index(_)))) {
            return Err(outside_function(
                "JSON_SET",
                "no rule creates a nested key or an array position".to_owned(),
            ));
        }
        let value = json_of(&pair[1], false, "JSON_SET")?;
        clean &= written_alike(&pair[1]);
        let function = match create {
            true => "json_set",
            false => "json_replace",
        };
        sql = format!(
            "{function}({sql}, {}, {value})",
            quoted_text(&duckdb_path(&steps))
        );
    }
    if create {
        sql = format!("CAST(CAST({sql} AS VARIANT) AS JSON)");
    }
    Ok(json_form(
        JsonText::Written {
            sql: &sql,
            clean,
            more: None,
        },
        (sql.clone(), BigqueryType::Json),
        construct,
        site,
    ))
}

/// JSON_ARRAY_APPEND or JSON_ARRAY_INSERT of `value` at `steps`: an array there gains it, a JSON null becomes an array of it, anything else stays.
fn array_edit(
    (name, construct): (&str, &str),
    x: &Emitted,
    (steps, value): (&[Step], &Emitted),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if is_null(x) {
        return Ok(null_of(BigqueryType::Json));
    }
    let x_sql = &x.sql;
    let sql = match name {
        "JSON_ARRAY_APPEND" => {
            let path = duckdb_path(steps);
            format!(
                "(CASE json_type({x_sql}, {0}) WHEN 'ARRAY' THEN json_insert({x_sql}, {1}, {2}) WHEN 'NULL' THEN json_set({x_sql}, {0}, json_array({3})) ELSE {x_sql} END)",
                quoted_text(&path),
                quoted_text(&format!("{path}[#]")),
                json_of(value, false, name)?,
                embedded(value, false, name)?
            )
        }
        _ => {
            let Some((Step::Index(index), parent)) = steps.split_last() else {
                return Err(outside_function(
                    name,
                    "JSON_ARRAY_INSERT's JSONPath ends with an array position".to_owned(),
                ));
            };
            let path = quoted_text(&duckdb_path(parent));
            let array = format!("coalesce(CAST(json_extract({x_sql}, {path}) AS JSON[]), [])");
            format!(
                "(CASE WHEN json_type({x_sql}, {path}) IN ('ARRAY', 'NULL') THEN json_set({x_sql}, {path}, to_json(list_concat(list_resize({array}[1:{index}], {index}, {JSON_NULL}), [{}], {array}[{}:]))) ELSE {x_sql} END)",
                json_of(value, false, name)?,
                index + 1
            )
        }
    };
    Ok(json_form(
        JsonText::Written {
            sql: &sql,
            clean: written_alike(x) && written_alike(value),
            more: None,
        },
        (sql.clone(), BigqueryType::Json),
        construct,
        site,
    ))
}

/// `x[index]` of JSON: an array's element at a position from 0, or an object's member by key; NULL where there is none.
pub(crate) fn json_subscript(
    x: &Emitted,
    index: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(JSON_RULE);
    if is_null(x) || is_null(index) {
        return Ok(null_of(BigqueryType::Json));
    }
    let (x_sql, i) = (&x.sql, &index.sql);
    let pointer = |key: &str| format!("'/' || replace(replace({key}, '~', '~0'), '/', '~1')");
    let sql = match (index.data_type, &index.constant) {
        (BigqueryType::Int64, Some(Constant::Int(position))) if *position < 0 => {
            return Ok(null_of(BigqueryType::Json));
        }
        (BigqueryType::Int64, Some(Constant::Int(position))) => {
            format!("json_extract({x_sql}, '$[{position}]')")
        }
        (BigqueryType::Int64, _) => {
            format!("(CASE WHEN {i} >= 0 THEN json_extract({x_sql}, {i}) END)")
        }
        (BigqueryType::String, Some(Constant::Text(key)))
            if !key.is_empty() && !key.contains(['"', '\\', '\'']) =>
        {
            format!(
                "json_extract({x_sql}, {})",
                quoted_text(&duckdb_path(&[Step::Key(key.clone())]))
            )
        }
        (BigqueryType::String, _) => format!(
            "(CASE WHEN json_type({x_sql}) = 'OBJECT' THEN json_extract({x_sql}, {}) END)",
            pointer(i)
        ),
        (other, _) => {
            return Err(outside_function(
                "JSON",
                format!("no rule subscripts JSON with a {}", other.name()),
            ));
        }
    };
    Ok(json_form(
        JsonText::Written {
            sql: &sql,
            clean: written_alike(x),
            more: None,
        },
        (sql.clone(), BigqueryType::Json),
        JSON_SUBSCRIPT_CONSTRUCT,
        site,
    ))
}
