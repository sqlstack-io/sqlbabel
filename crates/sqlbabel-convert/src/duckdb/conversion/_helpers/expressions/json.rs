//! JSON functions: DuckDB's JSON is text it has read as JSON, which BigQuery holds as a STRING and parses where a function reads its structure.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::constant;
use crate::duckdb::conversion::_helpers::expressions::json_literals::folded;
use crate::duckdb::conversion::_helpers::expressions::json_numbers::json_text;
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::text::{arity, text};
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::{quoted, string_literal};
use crate::duckdb::conversion::_helpers::support::tree::refused_function;
use crate::duckdb::conversion::constants::{
    JAVASCRIPT_RULE, JSON_CONTAINS, JSON_GROUP_STRUCTURE, JSON_MALFORMED_ERROR,
    JSON_NUMBER_RAISE_DIVERGENCE, JSON_NUMBER_TEXT_DIVERGENCE, JSON_ROOT_PATH, JSON_RULE,
    JSON_SURROGATE_ERROR, JSON_SURROGATE_PATTERN, JSON_SYNTAX_ERROR, JSON_SYNTAX_PATTERN,
    JSON_SYNTAX_RAISE_DIVERGENCE, SERDE_DEPTH_ERROR, UBIGINT_MAX,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted, Field};

/// Why literal JSON text nested past serde_json's 128 levels refuses.
const TOO_DEEP: &str = "no rule here reads JSON nested past 128 levels, which DuckDB reads";

/// The words DuckDB's parser reads as NaN or an infinity, in any case.
const SPECIAL_NUMBERS: &[&str] = &["nan", "inf", "infinity"];

/// The JSON document a function reads: none, a literal only DuckDB's parser reads, or a document and the BigQuery path to read at.
enum Document {
    Null,
    DuckdbOnly,
    At(Box<Emitted>, String),
}

/// How JSON text reads: as standard JSON, as JSON only DuckDB's parser reads, as no JSON, or nested too deep to tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spelling {
    Standard,
    DuckdbOnly,
    Invalid,
    TooDeep,
}

/// The JSON function `name` of converted arguments; `None` when `name` is no JSON function.
pub(crate) fn json_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let converted = match name {
        "json_type" => typed(name, args, site),
        "json_exists" => exists(name, args, site),
        "json_array_length" => array_length(name, args, site),
        "json_valid" => valid(name, args, site),
        "json_transform" | "from_json" | "json_transform_strict" | "from_json_strict" => {
            transform(name, args, site)
        }
        "json_structure" => match args {
            [doc] => structure(name, doc, site),
            _ => Err(arity(name, args.len())),
        },
        "json_keys" | "json_strip_nulls" | "json_pretty" | "json_normalize" | "json_remove"
        | "json_set" | "json_insert" | "json_replace" => ordered_members(name, args, site),
        "json_merge_patch" | "json_deep_merge" | "json_merge_patch_diff" | "json_contains" => {
            json_pair(name, args, site)
        }
        "json" => match args {
            [x] => json_read(name, (x, None), Read::Json, site),
            _ => Err(arity(name, args.len())),
        },
        "json_extract" | "json_extract_path" => path_read(name, args, Read::Json, site),
        "json_extract_string" | "json_extract_path_text" => path_read(name, args, Read::Text, site),
        "json_value" => path_read(name, args, Read::Scalar, site),
        _ => return None,
    };
    Some(converted)
}

/// A flat schema with one scalar field. Reject repeated names before parsing the schema as a map.
fn transform(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [doc, schema] = args else {
        return Err(arity(name, args.len()));
    };
    let unsupported = || {
        refused_function(
            name,
            "only a constant schema with one INTEGER or VARCHAR field converts".to_owned(),
        )
    };
    let Some(Constant::Text(schema)) = &schema.constant else {
        return Err(unsupported());
    };
    let Ok(Value::Object(fields)) = serde_json::from_str(schema) else {
        return Err(unsupported());
    };
    let (field, kind) = fields.iter().next().ok_or_else(unsupported)?;
    if schema.matches(':').count() != 1
        || field.is_empty()
        || !field.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(unsupported());
    }
    let ty = match kind.as_str().map(str::to_ascii_uppercase).as_deref() {
        Some("INTEGER" | "INT") => DuckdbType::INTEGER,
        Some("VARCHAR") => DuckdbType::Varchar,
        _ => return Err(unsupported()),
    };
    let input = match document_at(name, doc, None, site)? {
        Document::Null => "CAST(NULL AS STRING)".to_owned(),
        Document::DuckdbOnly => unparsed(DuckdbType::Json).sql,
        Document::At(x, _) => x.sql,
    };
    let _rule = site.log.rule(JAVASCRIPT_RULE);
    let integer = ty == DuckdbType::INTEGER;
    if integer {
        site.log.divergence("json_integer_text_raise", name);
    }
    let strict = name.ends_with("_strict");
    let key = string_literal(field);
    let column = quoted(field);
    let call = format!("sqlbabel_json_transform({input}, {key}, {integer}, {strict})");
    let sql = format!("CAST({call} AS STRUCT<{column} {}>)", ty.bigquery_name());
    let mut result = computed(sql, DuckdbType::Struct, true);
    result.fields.push(Field {
        name: field.clone(),
        data_type: ty,
        sql: format!("{}.{column}", result.sql),
    });
    Ok(result)
}

/// Group inference treats a SQL NULL row as JSON null, unlike scalar inference.
pub(crate) fn structure(name: &str, doc: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let grouped = name == JSON_GROUP_STRUCTURE;
    let input = match document_at(name, doc, None, site)? {
        Document::Null if grouped => "CAST(NULL AS STRING)".to_owned(),
        Document::Null => return Ok(constant(Constant::Null, DuckdbType::Json)),
        Document::DuckdbOnly => return Ok(unparsed(DuckdbType::Json)),
        Document::At(x, _) => x.sql,
    };
    let _rule = site.log.rule(JAVASCRIPT_RULE);
    let docs = if grouped {
        format!("ARRAY_AGG(IFNULL({input}, 'null'))")
    } else {
        format!("[{input}]")
    };
    Ok(computed(
        format!("sqlbabel_json_structure({docs})"),
        DuckdbType::Json,
        true,
    ))
}

/// A NULL left document starts a merge at the right document, but makes containment NULL.
fn json_pair(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [left, right] = args else {
        return Err(arity(name, args.len()));
    };
    let result = if name == JSON_CONTAINS {
        DuckdbType::Boolean
    } else {
        DuckdbType::Json
    };
    let a = match document_at(name, left, None, site)? {
        Document::Null if name != JSON_CONTAINS => "CAST(NULL AS STRING)".to_owned(),
        Document::Null => return Ok(constant(Constant::Null, result)),
        Document::DuckdbOnly => return Ok(unparsed(result)),
        Document::At(x, _) => x.sql,
    };
    let b = match document_at(name, right, None, site)? {
        Document::Null => return Ok(constant(Constant::Null, result)),
        Document::DuckdbOnly => return Ok(unparsed(result)),
        Document::At(x, _) => x.sql,
    };
    let _rule = site.log.rule(JAVASCRIPT_RULE);
    let op = string_literal(name.trim_start_matches("json_"));
    let call = format!("sqlbabel_json_pair({a}, {b}, {op})");
    let sql = if name == JSON_CONTAINS {
        format!("CAST({call} AS BOOL)")
    } else {
        call
    };
    Ok(computed(sql, result, true))
}

/// Operate on the original text: converting through a JSON object would discard duplicate keys.
fn ordered_members(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let (doc, path, replacement) = match (name, args) {
        ("json_keys" | "json_strip_nulls" | "json_pretty" | "json_normalize", [doc]) => {
            (doc, None, None)
        }
        ("json_keys" | "json_remove", [doc, path]) => (doc, Some(path), None),
        ("json_insert" | "json_set" | "json_replace", [doc, path, value]) => {
            (doc, Some(path), Some(value))
        }
        _ => return Err(arity(name, args.len())),
    };
    let key = if let Some(path) = path {
        let member = match &path.constant {
            Some(Constant::Text(path)) => path.strip_prefix("$."),
            _ => None,
        };
        match member {
            Some(s)
                if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') =>
            {
                string_literal(s)
            }
            _ => {
                return Err(refused_function(
                    name,
                    "only a constant top-level JSON member path converts".to_owned(),
                ));
            }
        }
    } else {
        "CAST(NULL AS STRING)".to_owned()
    };
    let value = match replacement {
        None => "''".to_owned(),
        Some(x)
            if matches!(
                x.data_type,
                DuckdbType::Signed {
                    bits: 8 | 16 | 32 | 64
                }
            ) && !x.integer_literal =>
        {
            format!("CAST({} AS STRING)", x.sql)
        }
        _ => {
            return Err(refused_function(
                name,
                "only a typed signed integer replacement converts".to_owned(),
            ));
        }
    };
    let result = match name {
        "json_keys" => DuckdbType::list_of(DuckdbType::Varchar),
        "json_pretty" => DuckdbType::Varchar,
        _ => DuckdbType::Json,
    };
    let input = match document_at(name, doc, None, site)? {
        Document::Null => return Ok(constant(Constant::Null, result)),
        Document::DuckdbOnly => return Ok(unparsed(result)),
        Document::At(x, _) => x.sql,
    };
    let _rule = site.log.rule(JAVASCRIPT_RULE);
    let op = string_literal(name.trim_start_matches("json_"));
    let call = format!("sqlbabel_json_members({input}, {op}, {key}, {value})");
    let sql = match name {
        "json_normalize" => {
            site.log.divergence("json_key_order_raise", name);
            format!("sqlbabel_json_normalize({input})")
        }
        "json_keys" => format!("JSON_VALUE_ARRAY(PARSE_JSON({call}))"),
        _ => call,
    };
    Ok(computed(sql, result, true))
}

/// What a JSON read returns: the value's JSON text, as `->`; its text, a string's content, as `->>`; or a scalar's JSON text and NULL for an array or object, as `json_value`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Read {
    Json,
    Text,
    Scalar,
}

/// A JSON read of `args`, a document and a path.
fn path_read(name: &str, args: &[Emitted], read: Read, site: Site<'_>) -> Result<Emitted, Refusal> {
    match args {
        [x, path] => json_read(name, (x, Some(path)), read, site),
        _ => Err(arity(name, args.len())),
    }
}

/// The value the JSON `x` holds at `path`, the root without one, read as `read` says, with each number written as DuckDB prints it; `[allow] json_number_text` keeps numbers as stored.
pub(crate) fn json_read(
    name: &str,
    (x, path): (&Emitted, Option<&Emitted>),
    read: Read,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let data_type = match read {
        Read::Json => DuckdbType::Json,
        Read::Text | Read::Scalar => DuckdbType::Varchar,
    };
    let path = path.map(|path| index_path(name, path)).transpose()?;
    let (x, path) = match document_at(name, x, path.as_ref(), site)? {
        Document::At(x, path) => (*x, path),
        Document::Null => return Ok(constant(Constant::Null, data_type)),
        Document::DuckdbOnly => return Ok(unparsed(data_type)),
    };
    if let Some(Constant::Text(document)) = &x.constant
        && let Some(value) = folded(document, &path, read)
    {
        return Ok(constant(
            value.map_or(Constant::Null, Constant::Text),
            data_type,
        ));
    }
    let guard = conflation_guard(&x.sql, &path);
    let path = string_literal(&path);
    let document = match x.constant {
        Some(_) => x.sql.clone(),
        None => format!(
            "IF({x} IS NULL OR {parsed} IS NOT NULL, {x}, NULL)",
            x = x.sql,
            parsed = parsed(&x.sql)
        ),
    };
    let query = match read {
        Read::Json => format!(
            "IFNULL(JSON_QUERY({document}, {path}), IF({} IS NULL, NULL, 'null'))",
            queried(&parsed(&x.sql), &path)
        ),
        Read::Text | Read::Scalar => format!("JSON_QUERY({document}, {path})"),
    };
    let (text, divergence) = match site.options.json_number_text {
        true => (json_text("q", false), JSON_NUMBER_TEXT_DIVERGENCE),
        false => (json_text("q", true), JSON_NUMBER_RAISE_DIVERGENCE),
    };
    site.log.divergence(divergence, construct(name));
    let value = match read {
        Read::Json => text,
        Read::Text => format!(
            "IF(REGEXP_CONTAINS(q, r'^[-0-9\\[{{]'), {text}, JSON_VALUE({document}, {path}))"
        ),
        Read::Scalar => format!("IF(REGEXP_CONTAINS(q, r'^[\\[{{]') OR q = 'null', NULL, {text})"),
    };
    let sql = match &x.constant {
        Some(Constant::Text(document)) if escapes_surrogate(document) => {
            site.log
                .divergence(JSON_SYNTAX_RAISE_DIVERGENCE, construct(name));
            return Ok(computed(
                format!("ERROR({})", string_literal(JSON_SURROGATE_ERROR)),
                data_type,
                true,
            ));
        }
        Some(_) => format!("WITH(q AS {query}, {value})"),
        None => format!(
            "IF(REGEXP_CONTAINS({x}, r'{JSON_SURROGATE_PATTERN}'), ERROR({error}), WITH(q AS {query}, {value}))",
            x = x.sql,
            error = string_literal(JSON_SURROGATE_ERROR),
        ),
    };
    let sql = guarded(guard.as_deref(), sql);
    Ok(Emitted {
        json_read: Some((sql.clone(), guarded(guard.as_deref(), query))),
        ..computed(sql, data_type, true)
    })
}

/// Whether the JSON text `text` escapes a surrogate, `\u` and a surrogate code unit.
fn escapes_surrogate(text: &str) -> bool {
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            continue;
        }
        let escape: String = characters.clone().take(3).collect();
        let mut code = escape.chars();
        if code.next() == Some('u')
            && matches!(code.next(), Some('d' | 'D'))
            && matches!(code.next(), Some('8'..='9' | 'a'..='f' | 'A'..='F'))
        {
            return true;
        }
        characters.next();
    }
    false
}

/// A JSON path given as an array index, `->0`, as the path text `$[0]`; DuckDB's index counted back from the end has no BigQuery path.
fn index_path(name: &str, path: &Emitted) -> Result<Emitted, Refusal> {
    match path.constant {
        Some(Constant::Int(index)) if index >= 0 => Ok(constant(
            Constant::Text(format!("$[{index}]")),
            DuckdbType::Varchar,
        )),
        Some(Constant::Int(_)) => Err(refused_function(
            name,
            "BigQuery reads no JSON index counted back from the end".to_owned(),
        )),
        _ => Ok(path.clone()),
    }
}

/// Text cast to JSON: a literal is read when it converts; other text keeps DuckDB's error where neither engine reads it, and raises where only DuckDB does.
pub(crate) fn parsed_json(value: Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(JSON_RULE);
    if let Some(Constant::Text(text)) = &value.constant {
        return match spelling(text) {
            Spelling::Standard => Ok(Emitted {
                data_type: DuckdbType::Json,
                ..value
            }),
            Spelling::DuckdbOnly => Ok(Emitted {
                data_type: DuckdbType::Json,
                ..value
            }),
            Spelling::Invalid => Err(refused_function(
                "cast",
                "DuckDB raises on this text, which no JSON parser reads".to_owned(),
            )),
            Spelling::TooDeep => Err(refused_function("cast", TOO_DEEP.to_owned())),
        };
    }
    site.log.divergence(JSON_SYNTAX_RAISE_DIVERGENCE, "cast");
    let x = &value.sql;
    Ok(computed(
        format!(
            "IF({x} IS NULL OR {parsed} IS NOT NULL, {x}, ERROR(IF(REGEXP_CONTAINS({x}, r'{JSON_SYNTAX_PATTERN}'), {syntax}, {malformed})))",
            parsed = safely_parsed(x),
            syntax = string_literal(JSON_SYNTAX_ERROR),
            malformed = string_literal(JSON_MALFORMED_ERROR),
        ),
        DuckdbType::Json,
        true,
    ))
}

/// `json_type(json[, path])`: the type DuckDB names, a number's by how it is written.
fn typed(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let (x, path) = match args {
        [x] => (x, None),
        [x, path] => (x, Some(path)),
        _ => return Err(arity(name, args.len())),
    };
    let (x, path) = match document_at(name, x, path, site)? {
        Document::At(x, path) => (*x, path),
        Document::Null => return Ok(constant(Constant::Null, DuckdbType::Varchar)),
        Document::DuckdbOnly => return Ok(unparsed(DuckdbType::Varchar)),
    };
    let guard = conflation_guard(&x.sql, &path);
    let path = string_literal(&path);
    let value = queried(&parsed(&x.sql), &path);
    let written = format!("JSON_QUERY({}, {path})", x.sql);
    let sql = format!(
        "CASE JSON_TYPE({value}) WHEN 'number' THEN CASE WHEN REGEXP_CONTAINS({written}, r'[.eE]') THEN 'DOUBLE' \
         WHEN STARTS_WITH({written}, '-') THEN IF(SAFE_CAST({written} AS INT64) IS NULL, 'DOUBLE', 'BIGINT') \
         WHEN SAFE_CAST({written} AS BIGNUMERIC) <= {UBIGINT_MAX} THEN 'UBIGINT' ELSE 'DOUBLE' END \
         WHEN 'string' THEN 'VARCHAR' ELSE UPPER(JSON_TYPE({value})) END"
    );
    Ok(computed(
        guarded(guard.as_deref(), sql),
        DuckdbType::Varchar,
        true,
    ))
}

/// `json_exists(json, path)`: whether the path names a value, a JSON null among them.
fn exists(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x, path] = args else {
        return Err(arity(name, args.len()));
    };
    let (x, path) = match document_at(name, x, Some(path), site)? {
        Document::At(x, path) => (*x, path),
        Document::Null => return Ok(constant(Constant::Null, DuckdbType::Boolean)),
        Document::DuckdbOnly => return Ok(unparsed(DuckdbType::Boolean)),
    };
    let guard = conflation_guard(&x.sql, &path);
    let path = string_literal(&path);
    let found = format!("{} IS NOT NULL", queried(&parsed(&x.sql), &path));
    let found = match guard {
        Some(guard) => format!("IFNULL({guard}, FALSE) AND {found}"),
        None => found,
    };
    let sql = match x.constant {
        Some(_) => found,
        None => format!("IF({} IS NULL, NULL, {found})", x.sql),
    };
    Ok(computed(sql, DuckdbType::Boolean, true))
}

/// `json_array_length(json[, path])`: an array's length, 0 for any other value and NULL where the path names none.
fn array_length(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let (x, path) = match args {
        [x] => (x, None),
        [x, path] => (x, Some(path)),
        _ => return Err(arity(name, args.len())),
    };
    let unsigned = DuckdbType::Unsigned { bits: 64 };
    let (x, path) = match document_at(name, x, path, site)? {
        Document::At(x, path) => (*x, path),
        Document::Null => return Ok(constant(Constant::Null, unsigned)),
        Document::DuckdbOnly => return Ok(unparsed(unsigned)),
    };
    let guard = conflation_guard(&x.sql, &path);
    let value = queried(&parsed(&x.sql), &string_literal(&path));
    let sql =
        format!("IFNULL(ARRAY_LENGTH(JSON_QUERY_ARRAY({value})), IF({value} IS NULL, NULL, 0))");
    Ok(computed(guarded(guard.as_deref(), sql), unsigned, true))
}

/// `json_valid(text)`: whether DuckDB reads the text as JSON; it raises where only DuckDB's parser does.
fn valid(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x] = args else {
        return Err(arity(name, args.len()));
    };
    let _rule = site.log.rule(JSON_RULE);
    if matches!(x.constant, Some(Constant::Null)) {
        return Ok(constant(Constant::Null, DuckdbType::Boolean));
    }
    if x.data_type == DuckdbType::Json {
        return Ok(computed(
            format!("IF({} IS NULL, NULL, TRUE)", x.sql),
            DuckdbType::Boolean,
            true,
        ));
    }
    let x = text(name, x, site)?;
    if let Some(Constant::Text(value)) = &x.constant {
        return match spelling(value) {
            Spelling::TooDeep => Err(refused_function(name, TOO_DEEP.to_owned())),
            read => Ok(constant(
                Constant::Bool(read != Spelling::Invalid),
                DuckdbType::Boolean,
            )),
        };
    }
    site.log.divergence(JSON_SYNTAX_RAISE_DIVERGENCE, name);
    Ok(computed(
        format!(
            "CASE WHEN {parsed} IS NOT NULL THEN TRUE WHEN REGEXP_CONTAINS({x}, r'{JSON_SYNTAX_PATTERN}') THEN ERROR({syntax}) WHEN {x} IS NOT NULL THEN FALSE END",
            parsed = safely_parsed(&x.sql),
            x = x.sql,
            syntax = string_literal(JSON_SYNTAX_ERROR),
        ),
        DuckdbType::Boolean,
        true,
    ))
}

/// The JSON document `x` reads and the BigQuery path literal `path` names, or `None` when either is NULL.
fn document_at(
    name: &str,
    x: &Emitted,
    path: Option<&Emitted>,
    site: Site<'_>,
) -> Result<Document, Refusal> {
    let _rule = site.log.rule(JSON_RULE);
    let x = match x.data_type {
        DuckdbType::Json => x.clone(),
        DuckdbType::Null => return Ok(Document::Null),
        _ => parsed_json(text(name, x, site)?, site)?,
    };
    match &x.constant {
        Some(Constant::Null) => return Ok(Document::Null),
        Some(Constant::Text(value)) if spelling(value) == Spelling::Standard => {}
        Some(_) => {
            site.log
                .divergence(JSON_SYNTAX_RAISE_DIVERGENCE, construct(name));
            return Ok(Document::DuckdbOnly);
        }
        None => site
            .log
            .divergence(JSON_SYNTAX_RAISE_DIVERGENCE, construct(name)),
    }
    let path = match path.map(|path| &path.constant) {
        None => "$".to_owned(),
        Some(Some(Constant::Null)) => return Ok(Document::Null),
        Some(Some(Constant::Text(path))) => bigquery_path(name, path)?,
        Some(_) => {
            return Err(refused_function(
                name,
                "no rule converts a JSON path known only when it runs".to_owned(),
            ));
        }
    };
    Ok(Document::At(Box::new(x), path))
}

/// The BigQuery JSONPath of DuckDB's `path`: `$` with keys and non-negative indexes, or a bare key.
fn bigquery_path(name: &str, path: &str) -> Result<String, Refusal> {
    let unread = |why: &str| {
        refused_function(
            name,
            format!("no rule converts the JSON path `{path}`: {why}"),
        )
    };
    let Some(mut rest) = path.strip_prefix('$') else {
        return match path.starts_with('/') || path.contains(['"', '\\']) {
            true => Err(unread(
                "BigQuery reads no JSON pointer or quoted key like it",
            )),
            false => Ok(format!("$.{}", key(path))),
        };
    };
    let mut written = String::from("$");
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix(".\"") {
            let Some(end) = after.find('"') else {
                return Err(unread("a quoted key does not end"));
            };
            if after[..end].contains('\\') {
                return Err(unread("BigQuery reads no escape in a quoted key"));
            }
            written.push_str(&format!(".\"{}\"", &after[..end]));
            rest = &after[end + 1..];
        } else if let Some(after) = rest.strip_prefix('.') {
            let end = after.find(['.', '[']).unwrap_or(after.len());
            let name = &after[..end];
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(unread("only plain keys convert unquoted"));
            }
            written.push('.');
            written.push_str(name);
            rest = &after[end..];
        } else if let Some(after) = rest.strip_prefix('[') {
            let end = after.find(']').unwrap_or(after.len());
            let index = &after[..end];
            if index.is_empty() || !index.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(unread(
                    "BigQuery reads no negative, counted-back or wildcard index",
                ));
            }
            written.push_str(&format!("[{index}]"));
            rest = after.get(end + 1..).unwrap_or_default();
        } else {
            return Err(unread("only keys and indexes convert"));
        }
    }
    Ok(written)
}

/// A bare key as a JSONPath step: plain when it is a plain name, quoted otherwise.
fn key(name: &str) -> String {
    match !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        true => name.to_owned(),
        false => format!("\"{name}\""),
    }
}

/// Where BigQuery's `path` would read an object member as an array item or the reverse: each `[n]` step must meet an array and each all-digit key an object, as DuckDB requires; `None` when no step can be misread.
fn conflation_guard(x: &str, path: &str) -> Option<String> {
    let mut checks: Vec<String> = Vec::new();
    let mut rest = path.strip_prefix('$')?;
    let mut prefix = String::from("$");
    while !rest.is_empty() {
        let (step, after, kind) = if let Some(after) = rest.strip_prefix(".\"") {
            let end = after.find('"')? + 3;
            let key = &rest[2..end - 1];
            (&rest[..end], &rest[end..], digits(key).then_some("object"))
        } else if let Some(after) = rest.strip_prefix('.') {
            let end = after.find(['.', '[']).unwrap_or(after.len()) + 1;
            (
                &rest[..end],
                &rest[end..],
                digits(&rest[1..end]).then_some("object"),
            )
        } else {
            let end = rest.find(']')? + 1;
            (&rest[..end], &rest[end..], Some("array"))
        };
        if let Some(kind) = kind {
            let parent = queried(&parsed(x), &string_literal(&prefix));
            checks.push(format!("JSON_TYPE({parent}) = '{kind}'"));
        }
        prefix.push_str(step);
        rest = after;
    }
    (!checks.is_empty()).then(|| checks.join(" AND "))
}

/// Whether `key` is all ASCII digits, a key BigQuery also reads as an array index.
fn digits(key: &str) -> bool {
    !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_digit())
}

/// `sql` where `guard` holds, NULL otherwise.
fn guarded(guard: Option<&str>, sql: String) -> String {
    match guard {
        Some(guard) => format!("IF({guard}, {sql}, NULL)"),
        None => sql,
    }
}

/// The construct a known difference names for the function `name`: `operator` for `->` and `->>`.
fn construct(name: &str) -> &str {
    match name {
        "->" | "->>" => "operator",
        other => other,
    }
}

/// The guard's raise where BigQuery cannot parse a literal DuckDB reads, of the type the function returns.
fn unparsed(data_type: DuckdbType) -> Emitted {
    computed(
        format!("ERROR({})", string_literal(JSON_SYNTAX_ERROR)),
        data_type,
        true,
    )
}

/// BigQuery's parse of the JSON text `x`, reading wide integers as DuckDB does.
fn parsed(x: &str) -> String {
    format!("PARSE_JSON({x}, wide_number_mode => 'round')")
}

/// As [`parsed`], NULL where BigQuery's parser rejects the text.
fn safely_parsed(x: &str) -> String {
    format!("SAFE.PARSE_JSON({x}, wide_number_mode => 'round')")
}

/// The value at the BigQuery path literal `path` of the parsed JSON `value`.
fn queried(value: &str, path: &str) -> String {
    match path == JSON_ROOT_PATH {
        true => value.to_owned(),
        false => format!("JSON_QUERY({value}, {path})"),
    }
}

/// How `text` reads: standard JSON, JSON once DuckDB's extra spellings are standardized, neither, or nested too deep to tell.
pub(crate) fn spelling(text: &str) -> Spelling {
    match parse(text) {
        Spelling::Invalid => match standardized(text).as_deref().map(parse) {
            Some(Spelling::Standard) => Spelling::DuckdbOnly,
            Some(Spelling::TooDeep) => Spelling::TooDeep,
            _ => Spelling::Invalid,
        },
        read => read,
    }
}

/// How serde_json reads `text`: standard JSON, no JSON, or nested past its depth limit.
fn parse(text: &str) -> Spelling {
    match serde_json::from_str::<Value>(text) {
        Ok(_) => Spelling::Standard,
        Err(error) if error.to_string().starts_with(SERDE_DEPTH_ERROR) => Spelling::TooDeep,
        Err(_) => Spelling::Invalid,
    }
}

/// Drop trailing commas and stand in for nonfinite doubles with a JSON double, preserving type but not value.
pub(crate) fn standardized(text: &str) -> Option<String> {
    let mut written = String::with_capacity(text.len());
    let mut changed = false;
    let mut in_string = false;
    let mut escaped = false;
    let mut characters = text.char_indices().peekable();
    while let Some((index, character)) = characters.next() {
        if in_string {
            written.push(character);
            match (escaped, character) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
            continue;
        }
        match character {
            '"' => {
                in_string = true;
                written.push(character);
            }
            ',' if trailing_comma(&written, &text[index + 1..]) => changed = true,
            '-' | '0'..='9' | 'a'..='z' | 'A'..='Z' => {
                let end = text[index..]
                    .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '+' | '.')))
                    .map_or(text.len(), |offset| index + offset);
                let token = &text[index..end];
                while characters.peek().is_some_and(|(next, _)| *next < end) {
                    characters.next();
                }
                match special_number(token) {
                    true => {
                        written.push_str("0.0");
                        changed = true;
                    }
                    false => written.push_str(token),
                }
            }
            _ => written.push(character),
        }
    }
    changed.then_some(written)
}

/// Whether a comma, after what `written` holds and before `rest`, closes its array or object: it follows a value and only whitespace stands before the closing bracket.
fn trailing_comma(written: &str, rest: &str) -> bool {
    let follows_value = written
        .trim_end()
        .ends_with(|c: char| !matches!(c, '[' | '{' | ',' | ':'));
    follows_value && rest.trim_start().starts_with([']', '}'])
}

/// Whether `token` is NaN or an infinity in any case, signed or not, or a number past the double range.
fn special_number(token: &str) -> bool {
    let unsigned = token
        .strip_prefix('-')
        .unwrap_or(token)
        .to_ascii_lowercase();
    if SPECIAL_NUMBERS.contains(&unsigned.as_str()) {
        return true;
    }
    let Ok(serde::de::IgnoredAny) = serde_json::from_str(token) else {
        return false;
    };
    token.parse::<f64>().is_ok_and(f64::is_infinite)
}
