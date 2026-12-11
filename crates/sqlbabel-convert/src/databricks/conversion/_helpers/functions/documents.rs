//! CSV, XML and Avro text: FROM_CSV, with a separator, and TO_CSV of one line, SCHEMA_OF_CSV of one plain line, TO_XML of a struct, with a rowTag, or of a VARIANT, and SCHEMA_OF_AVRO of a constant record schema, as Databricks reads and writes them. A value no recording shows Databricks reading or writing raises.

use std::collections::BTreeSet;

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::{bound, quoted_text, typed};
use crate::databricks::conversion::_helpers::functions::dates::iso_date_holds;
use crate::databricks::conversion::_helpers::functions::jsons::{
    field_pairs, struct_value, textual,
};
use crate::databricks::conversion::_helpers::functions::structs::{
    date_text, double_text, struct_type, year_written, zulu_timestamp_text,
};
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    node_kind, outside_function, refused_function,
};
use crate::databricks::conversion::_helpers::support::typing::{
    Folded, folded_text, schema_struct,
};
use crate::databricks::conversion::constants::{
    FROM_CSV_NAME, LAMBDA_DOCUMENT, LAMBDA_ELEMENT, LAMBDA_KEY, LAMBDA_TEXT, MAX_DECIMAL_PRECISION,
    SCHEMA_OF_AVRO_NAME, SCHEMA_OF_CSV_NAME, SECONDS_PER_DAY, SECONDS_PER_HOUR, SECONDS_PER_MINUTE,
    STRING_FUNCTION_RULE, TO_CSV_NAME, TO_XML_NAME,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted, StructField};
use crate::databricks::text_formats::constants::{
    AVRO_ARRAY, AVRO_MAP, AVRO_NULL, AVRO_PRIMITIVES, AVRO_RECORD, CSV_COMMENT_START, CSV_FIELD,
    CSV_LINE, CSV_NAN, CSV_PLAIN_FIELD, CSV_PLAIN_NUMBER, CSV_QUOTED_FIELD, CSV_QUOTED_TEXT,
    CSV_SEPARATOR_OPTION, CSV_UNREAD_INTEGER, CSV_WRITTEN_FIELD, DOCUMENT_RECORDING_ERROR,
    JAVA_PLAIN_DECIMAL_SCALE, JSON_WHOLE_NUMBER, SCHEMA_PLAIN_NAME, TEXT_LENIENT_DATE,
    TEXT_LOCAL_TIMESTAMP, XML_ATTRIBUTE_PREFIX, XML_ESCAPED, XML_INDENT, XML_ROW,
    XML_ROW_TAG_OPTION, XML_UNWRITTEN_TEXT, XML_VALUE_TAG,
};

/// The CSV or XML function `name` of `args`; `None` for any other name.
pub(crate) fn document_call(
    name: &str,
    args: &[Value],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let convert: fn(&[Value], Site<'_>) -> Result<Emitted, Refusal> = match name {
        FROM_CSV_NAME => from_csv,
        TO_CSV_NAME => to_csv,
        SCHEMA_OF_CSV_NAME => schema_of_csv,
        SCHEMA_OF_AVRO_NAME => schema_of_avro,
        TO_XML_NAME => to_xml,
        _ => return None,
    };
    let _rule = site.log.rule(STRING_FUNCTION_RULE);
    Some(convert(args, site))
}

/// Whether a CSV or XML conversion reads or writes a field of `data_type`: an integer or a string.
fn plain_type(data_type: DatabricksType) -> bool {
    data_type.is_integral() || data_type == DatabricksType::String
}

/// The types FROM_CSV reads a field into: integers, DOUBLE, STRING, BOOLEAN, DATE and TIMESTAMP.
fn csv_readable(data_type: DatabricksType) -> bool {
    plain_type(data_type)
        || matches!(
            data_type,
            DatabricksType::Double
                | DatabricksType::Boolean
                | DatabricksType::Date
                | DatabricksType::Timestamp
        )
}

/// The types TO_CSV writes a field of: those FROM_CSV reads, and a DECIMAL whose Java text is never scientific.
fn csv_written(data_type: DatabricksType) -> bool {
    match data_type {
        DatabricksType::Decimal { scale, .. } => scale <= JAVA_PLAIN_DECIMAL_SCALE,
        data_type => csv_readable(data_type),
    }
}

/// `FROM_CSV(text, schema)` with a literal schema of fields `csv_readable` admits, and `FROM_CSV(text, schema, map('sep', c))` with fields separated by `c` instead of a comma, read as the recordings show: fields split at separators outside double quotes, a quoted field read without its quotes, a missing field NULL and an extra one ignored; an empty field NULL; an integer field holding no digit, or a whole number with blanks at an edge, NULL for that field alone; a BOOLEAN of `true` or `false` in any case, a DATE of `yyyy-M-d`, and a TIMESTAMP without a zone in the session's. Other quoting, a quoted empty or blank-edged string, and any other value a field's type cannot hold raise.
fn from_csv(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let (text, schema, options) = match args {
        [text, schema] => (text, schema, None),
        [text, schema, options] => (text, schema, Some(options)),
        _ => {
            return Err(refused_function(
                FROM_CSV_NAME,
                "no rule converts FROM_CSV without a schema".to_owned(),
            ));
        }
    };
    let fields = schema_struct(FROM_CSV_NAME, schema, csv_readable)?;
    let text = expression(text, site)?;
    if !textual(&text) {
        return Err(outside_function(
            FROM_CSV_NAME,
            format!(
                "Databricks rejects FROM_CSV of {}: it reads only STRING",
                text.data_type.name()
            ),
        ));
    }
    let separator = options.map(csv_separator).transpose()?.unwrap_or(',');
    let separated = |pattern: &str| pattern.replace(',', &regex_char(separator));
    let data_type = struct_type(&field_pairs(fields));
    let parts = LAMBDA_ELEMENT;
    let unread = raised(DOCUMENT_RECORDING_ERROR);
    let values: Vec<String> = (1..)
        .zip(fields)
        .map(|(at, field)| {
            let part = format!("{parts}[{at}]");
            let quoted = format!("starts_with({part}, '\"')");
            let inner = format!("{part}[2:-2]");
            let dated = |pattern: &str, name: &str| {
                let read = format!("TRY_CAST({part} AS {name})");
                format!(
                    "CASE WHEN {part} IS NULL OR {part} = '' THEN NULL \
                     WHEN regexp_full_match({part}, '{pattern}') AND {read} IS NOT NULL THEN {read} \
                     ELSE {unread} END"
                )
            };
            match field.data_type {
                DatabricksType::String => format!(
                    "CASE WHEN {part} IS NULL OR {part} = '' THEN NULL \
                     WHEN {quoted} AND regexp_full_match({inner}, '{CSV_QUOTED_TEXT}') THEN {inner} \
                     WHEN NOT {quoted} AND regexp_full_match({part}, '{}') THEN {part} \
                     ELSE {unread} END",
                    separated(CSV_PLAIN_FIELD)
                ),
                DatabricksType::Double => format!(
                    "CASE WHEN {part} IS NULL OR {part} = '' THEN NULL \
                     WHEN regexp_full_match({part}, '{CSV_PLAIN_NUMBER}') THEN CAST({part} AS DOUBLE) \
                     ELSE {unread} END"
                ),
                DatabricksType::Boolean => format!(
                    "CASE WHEN {part} IS NULL OR {part} = '' THEN NULL \
                     WHEN lower({part}) IN ('true', 'false') THEN CAST({part} AS BOOLEAN) \
                     ELSE {unread} END"
                ),
                DatabricksType::Date => dated(TEXT_LENIENT_DATE, "DATE"),
                DatabricksType::Timestamp => dated(TEXT_LOCAL_TIMESTAMP, "TIMESTAMPTZ"),
                data_type => {
                    let read = format!("TRY_CAST({part} AS {})", data_type.duckdb_name());
                    format!(
                        "CASE WHEN {part} IS NULL OR {part} IN ('', '\"\"') THEN NULL \
                         WHEN regexp_full_match({part}, '{JSON_WHOLE_NUMBER}') AND {read} IS NOT NULL THEN {read} \
                         WHEN regexp_full_match({part}, '{CSV_UNREAD_INTEGER}') THEN NULL \
                         ELSE {unread} END"
                    )
                }
            }
        })
        .collect();
    let t = LAMBDA_TEXT;
    let split = format!(
        "regexp_extract_all({t} || '{separator}', '{}', 1)",
        separated(&format!("({CSV_FIELD}),"))
    );
    let body = format!(
        "CASE WHEN {t} IS NULL THEN NULL WHEN NOT regexp_full_match({t}, '{}') THEN {unread} ELSE {} END",
        separated(CSV_LINE),
        bound(&split, parts, &struct_value(fields, &values))
    );
    Ok(typed(
        format!(
            "CAST({} AS {})",
            bound(&text.sql, t, &body),
            data_type.duckdb_name()
        ),
        data_type,
    ))
}

/// The separator FROM_CSV's `options` name, `map('sep', c)` of one ASCII punctuation character `c` other than a quote, apostrophe, backslash or univocity's comment character `#`; any other options are refused, as no recording shows Databricks reading them.
fn csv_separator(options: &Value) -> Result<char, Refusal> {
    constant_option(options)
        .filter(|(key, _)| key == CSV_SEPARATOR_OPTION)
        .and_then(|(_, value)| {
            let mut characters = value.chars();
            match (characters.next(), characters.next()) {
                (Some(separator), None)
                    if separator.is_ascii_punctuation()
                        && !matches!(separator, '"' | '\'' | '\\' | '#') =>
                {
                    Some(separator)
                }
                _ => None,
            }
        })
        .ok_or_else(|| {
            refused_function(
                FROM_CSV_NAME,
                "no rule converts FROM_CSV with options other than a sep of one punctuation character"
                    .to_owned(),
            )
        })
}

/// The punctuation character `separator` as a regular expression matches it, in a bracketed class or outside one: a comma as it is, any other escaped.
fn regex_char(separator: char) -> String {
    match separator {
        ',' => ",".to_owned(),
        other => format!("\\{other}"),
    }
}

/// The key and value of `options` when it is `map(key, value)` of one pair of constant strings, as a CSV or XML function's options; `None` for any other options.
fn constant_option(options: &Value) -> Option<(String, String)> {
    let Some(("function", call)) = node_kind(options) else {
        return None;
    };
    if !call["name"]
        .as_str()
        .is_some_and(|name| name.eq_ignore_ascii_case("map"))
    {
        return None;
    }
    match call["args"].as_array().map(Vec::as_slice) {
        Some([key, value]) => match (folded_text(key), folded_text(value)) {
            (Folded::Text(key), Folded::Text(value)) => Some((key, value)),
            _ => None,
        },
        _ => None,
    }
}

/// `TO_CSV(struct)` of the fields `csv_written` admits: one line, a string with a comma, quote or line break quoted and its quotes escaped `\"`, blanks before a plain string dropped, NULL or empty written `""`, a DOUBLE as `double_text` writes it, and a TIMESTAMP in a session at offset zero to the millisecond with a `Z`; any other NULL, a string with a backslash, a carriage return, or any other character up to U+0020 at an edge, and a first field starting with univocity's comment character `#`, raise.
fn to_csv(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = args else {
        return Err(refused_function(
            TO_CSV_NAME,
            "no rule converts TO_CSV with options".to_owned(),
        ));
    };
    let value = expression(value, site)?;
    let fields = written_struct(TO_CSV_NAME, &value, "a struct", csv_written)?;
    let row = LAMBDA_DOCUMENT;
    let unwritten = raised(DOCUMENT_RECORDING_ERROR);
    let parts: Vec<String> = fields
        .iter()
        .enumerate()
        .map(|(position, field)| {
            let member = format!("struct_extract({row}, {})", quoted_text(field.name));
            match field.data_type {
                DatabricksType::String => format!(
                    "CASE WHEN {member} IS NULL OR {member} = '' THEN '\"\"' \
                     {commented}WHEN regexp_full_match({member}, '{CSV_WRITTEN_FIELD}') THEN {member} \
                     WHEN regexp_full_match({member}, ' +({CSV_WRITTEN_FIELD})') THEN ltrim({member}, ' ') \
                     WHEN regexp_full_match({member}, '{CSV_QUOTED_FIELD}') \
                     THEN '\"' || replace({member}, '\"', '\\\"') || '\"' ELSE {unwritten} END",
                    commented = match position {
                        0 => format!(
                            "WHEN regexp_matches({member}, '{CSV_COMMENT_START}') THEN {unwritten} "
                        ),
                        _ => String::new(),
                    }
                ),
                DatabricksType::Double => format!("coalesce({}, '\"\"')", double_text(&member)),
                DatabricksType::Timestamp => format!(
                    "CASE WHEN {member} IS NULL THEN {unwritten} ELSE {} END",
                    zulu_timestamp_text(&member, &unwritten)
                ),
                DatabricksType::Date => format!(
                    "CASE WHEN {member} IS NULL THEN {unwritten} ELSE {} END",
                    date_text(&member)
                ),
                _ => format!(
                    "CASE WHEN {member} IS NULL THEN {unwritten} ELSE CAST({member} AS VARCHAR) END"
                ),
            }
        })
        .collect();
    let body = format!(
        "CASE WHEN {row} IS NULL THEN NULL ELSE {} END",
        parts.join(" || ',' || ")
    );
    Ok(typed(bound(&value.sql, row, &body), DatabricksType::String))
}

/// The fields of `value`, a struct of fields whose types `name` `writes`; Databricks rejects anything but `accepted`.
fn written_struct(
    name: &str,
    value: &Emitted,
    accepted: &str,
    writes: fn(DatabricksType) -> bool,
) -> Result<&'static [StructField], Refusal> {
    match value.data_type {
        DatabricksType::Struct(fields) if fields.iter().all(|field| writes(field.data_type)) => {
            Ok(fields)
        }
        DatabricksType::Struct(_) => Err(refused_function(
            name,
            format!(
                "no rule writes {name} of {} as Databricks does",
                value.data_type.name()
            ),
        )),
        DatabricksType::Null => Err(refused_function(
            name,
            format!("no rule types {name} of a bare NULL"),
        )),
        other => Err(outside_function(
            name,
            format!(
                "Databricks rejects {name} of {}: it writes only {accepted}",
                other.name()
            ),
        )),
    }
}

/// `SCHEMA_OF_CSV(text)` of a constant line holding some field text: `STRUCT<_c0: T, ...>`, each field's type as [`csv_type`] infers it. Databricks rejects text that is no constant; a line of empty fields, and any field `csv_type` does not infer, are refused, as no recording shows how Databricks infers them.
fn schema_of_csv(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [text] = args else {
        return Err(refused_function(
            SCHEMA_OF_CSV_NAME,
            "no rule converts SCHEMA_OF_CSV with options".to_owned(),
        ));
    };
    let line = match folded_text(text) {
        Folded::Text(line) => line,
        Folded::Rejected => {
            expression(text, site)?;
            return Err(outside_function(
                SCHEMA_OF_CSV_NAME,
                "Databricks infers SCHEMA_OF_CSV only from a constant string".to_owned(),
            ));
        }
        Folded::Unjudged => {
            return Err(refused_function(
                SCHEMA_OF_CSV_NAME,
                "no rule infers SCHEMA_OF_CSV of an expression other than a constant string"
                    .to_owned(),
            ));
        }
    };
    if line.split(',').all(str::is_empty) {
        return Err(refused_function(
            SCHEMA_OF_CSV_NAME,
            "no rule infers SCHEMA_OF_CSV of a line without field text, which Databricks fails on"
                .to_owned(),
        ));
    }
    let mut types: Vec<String> = Vec::new();
    for (at, field) in line.split(',').enumerate() {
        let Some(name) = csv_type(field) else {
            return Err(refused_function(
                SCHEMA_OF_CSV_NAME,
                format!("no rule infers the CSV field `{field}` as Databricks does"),
            ));
        };
        types.push(format!("_c{at}: {name}"));
    }
    Ok(typed(
        quoted_text(&format!("STRUCT<{}>", types.join(", "))),
        DatabricksType::String,
    ))
}

/// The type Databricks's CSV inference gives `field`, as the recordings show, `None` for any other: INT for a whole number INT holds; DECIMAL(p,0) for one past BIGINT of p digits, no leading zero and at most 38 digits; DOUBLE for a plain decimal, a whole number with a positive exponent, or `NaN`; BOOLEAN for `true` or `false`; DATE for a `yyyy-MM-dd` day from year 0001; TIMESTAMP for such a day and a `HH:mm:ss` time; STRING for an empty field or for letters naming no boolean or special number. A field in double quotes is inferred from its inside, which must hold text and no quote or backslash.
fn csv_type(field: &str) -> Option<String> {
    if let Some(inside) = field
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        return match inside.is_empty() || inside.contains(['"', '\\']) {
            true => None,
            false => csv_type(inside),
        };
    }
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let unsigned = field.strip_prefix('-').unwrap_or(field);
    if digits(unsigned) {
        let wide = field.parse::<i64>().is_err() && !unsigned.starts_with('0');
        return match field.parse::<i32>() {
            Ok(_) => Some("INT".to_owned()),
            Err(_) if wide && unsigned.len() <= usize::from(MAX_DECIMAL_PRECISION) => {
                Some(format!("DECIMAL({},0)", unsigned.len()))
            }
            Err(_) => None,
        };
    }
    let plain_decimal = unsigned
        .split_once('.')
        .is_some_and(|(whole, fraction)| digits(whole) && digits(fraction));
    let exponent = unsigned
        .split_once('e')
        .is_some_and(|(whole, power)| digits(whole) && digits(power) && !power.starts_with('0'));
    if plain_decimal || exponent || field == CSV_NAN {
        return Some("DOUBLE".to_owned());
    }
    if matches!(field, "true" | "false") {
        return Some("BOOLEAN".to_owned());
    }
    let day = |text: &str| !text.starts_with("0000") && iso_date_holds(text) == Some(true);
    if day(field) {
        return Some("DATE".to_owned());
    }
    if let Some((date, time)) = field.split_once(' ')
        && day(date)
        && csv_time(time)
    {
        return Some("TIMESTAMP".to_owned());
    }
    let special = ["true", "false", "nan", "inf", "infinity", "null"];
    let letters = field.bytes().all(|byte| byte.is_ascii_alphabetic());
    (letters && !special.contains(&field.to_ascii_lowercase().as_str()))
        .then(|| "STRING".to_owned())
}

/// Whether `text` is a `HH:mm:ss` time of an hour below 24 and a minute and second below 60.
fn csv_time(text: &str) -> bool {
    let parts: Vec<Option<i64>> = text.split(':').map(two_digit_value).collect();
    let [Some(hour), Some(minute), Some(second)] = parts.as_slice() else {
        return false;
    };
    *hour < SECONDS_PER_DAY / SECONDS_PER_HOUR
        && *minute < SECONDS_PER_HOUR / SECONDS_PER_MINUTE
        && *second < SECONDS_PER_MINUTE
}

/// The value of `part` written as exactly two ASCII digits, `None` for other text.
fn two_digit_value(part: &str) -> Option<i64> {
    let [high, low] = part.as_bytes() else {
        return None;
    };
    let digit = |byte: u8| i64::from(byte - b'0');
    (high.is_ascii_digit() && low.is_ascii_digit()).then(|| digit(*high) * 10 + digit(*low))
}

/// `SCHEMA_OF_AVRO(schema)` of a constant Avro record schema: the struct Databricks names for it, each record field `NOT NULL` unless its type is a union of `null` and one other type. Records, arrays, maps and the primitive types a recording shows are named; Databricks rejects a schema that is no constant, and any other schema is refused, as no recording shows how Databricks names it.
fn schema_of_avro(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [text] = args else {
        return Err(refused_function(
            SCHEMA_OF_AVRO_NAME,
            "no rule converts SCHEMA_OF_AVRO with options".to_owned(),
        ));
    };
    let schema = match folded_text(text) {
        Folded::Text(schema) => schema,
        Folded::Rejected => {
            expression(text, site)?;
            return Err(outside_function(
                SCHEMA_OF_AVRO_NAME,
                "Databricks reads SCHEMA_OF_AVRO only from a constant string".to_owned(),
            ));
        }
        Folded::Unjudged => {
            return Err(refused_function(
                SCHEMA_OF_AVRO_NAME,
                "no rule reads SCHEMA_OF_AVRO of an expression other than a constant string"
                    .to_owned(),
            ));
        }
    };
    let parsed: Value = match serde_json::from_str(&schema) {
        Ok(parsed) => parsed,
        Err(error) => {
            return Err(refused_function(
                SCHEMA_OF_AVRO_NAME,
                format!("no rule names an Avro schema that is not JSON: {error}"),
            ));
        }
    };
    let record = parsed.get("type").and_then(Value::as_str) == Some(AVRO_RECORD);
    let named = if record && distinct_record_names(&parsed) {
        avro_type(&parsed)
    } else {
        None
    };
    let Some(named) = named else {
        return Err(refused_function(
            SCHEMA_OF_AVRO_NAME,
            "no rule names an Avro schema other than a record of named fields, arrays, maps, nullable unions and the int, long, double, boolean and string types"
                .to_owned(),
        ));
    };
    Ok(typed(quoted_text(&named), DatabricksType::String))
}

/// Whether no record name appears twice in `schema`, which Avro rejects.
fn distinct_record_names(schema: &Value) -> bool {
    let names = record_names(schema);
    names.iter().collect::<BTreeSet<_>>().len() == names.len()
}

/// The name of every record `node` defines, at any depth.
fn record_names(node: &Value) -> Vec<&str> {
    let mut names: Vec<&str> = Vec::new();
    match node {
        Value::Object(fields) => {
            if fields.get("type").and_then(Value::as_str) == Some(AVRO_RECORD)
                && let Some(name) = fields.get("name").and_then(Value::as_str)
            {
                names.push(name);
            }
            for value in fields.values() {
                names.extend(record_names(value));
            }
        }
        Value::Array(items) => {
            for item in items {
                names.extend(record_names(item));
            }
        }
        _ => {}
    }
    names
}

/// The type Databricks names for the Avro type `schema`, `None` where no recording shows it.
fn avro_type(schema: &Value) -> Option<String> {
    if let Some(primitive) = schema.as_str() {
        return AVRO_PRIMITIVES
            .iter()
            .find(|(avro, _)| *avro == primitive)
            .map(|(_, name)| (*name).to_owned());
    }
    match schema.get("type").and_then(Value::as_str)? {
        AVRO_RECORD => avro_record(schema),
        AVRO_ARRAY => Some(format!("ARRAY<{}>", avro_type(schema.get("items")?)?)),
        AVRO_MAP => Some(format!(
            "MAP<STRING, {}>",
            avro_type(schema.get("values")?)?
        )),
        _ => None,
    }
}

/// `STRUCT<field: TYPE [NOT NULL], ...>` for a plainly named Avro record of plainly named, distinct fields.
fn avro_record(record: &Value) -> Option<String> {
    if !record
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(plain_name)
    {
        return None;
    }
    let fields = record.get("fields").and_then(Value::as_array)?;
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut named: Vec<String> = Vec::with_capacity(fields.len());
    for field in fields {
        let field_name = field.get("name").and_then(Value::as_str)?;
        if !plain_name(field_name) || !seen.insert(field_name) {
            return None;
        }
        let (field_type, required) = match field.get("type")? {
            Value::Array(union) => (avro_nullable(union)?, ""),
            other => (avro_type(other)?, " NOT NULL"),
        };
        named.push(format!("{field_name}: {field_type}{required}"));
    }
    (!named.is_empty()).then(|| format!("STRUCT<{}>", named.join(", ")))
}

/// The type of a union of `null` and one other type, given in that order, which makes a record field nullable.
fn avro_nullable(union: &[Value]) -> Option<String> {
    let [first, second] = union else {
        return None;
    };
    if first.as_str() != Some(AVRO_NULL) {
        return None;
    }
    avro_type(second)
}

/// Whether `name` is a plain identifier, which Databricks names without quoting.
fn plain_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '_'))
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_'))
}

/// `TO_XML(value)` of a struct or a VARIANT, and `TO_XML(struct, map('rowTag', name))`, as Databricks writes it: a struct as [`xml_element`] writes it in a `ROW` element or the one `rowTag` names; a VARIANT object's fields in key order, an array's elements each in a row of its own, a string or whole number as the row's text, and any other VARIANT value raising.
fn to_xml(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let (value, row_tag) = match args {
        [value] => (value, None),
        [value, options] => (value, Some(xml_row_tag(options)?)),
        _ => {
            return Err(refused_function(
                TO_XML_NAME,
                "no rule converts TO_XML with options other than rowTag".to_owned(),
            ));
        }
    };
    let value = expression(value, site)?;
    let row = LAMBDA_DOCUMENT;
    let unwritten = raised(DOCUMENT_RECORDING_ERROR);
    let body = match (value.data_type, row_tag) {
        (DatabricksType::Variant, None) => {
            let k = LAMBDA_KEY;
            let e = LAMBDA_ELEMENT;
            let member = format!("json_extract({row}, '$.\"' || {k} || '\"')");
            format!(
                "CASE WHEN {row} IS NULL THEN NULL \
                 WHEN json_type({row}) = 'OBJECT' AND len(json_keys({row})) > 0 \
                 AND list_bool_and(list_transform(json_keys({row}), lambda {k}: regexp_full_match({k}, '{SCHEMA_PLAIN_NAME}'))) \
                 THEN '<{XML_ROW}>' || chr(10) || array_to_string(list_transform(list_sort(json_keys({row})), \
                 lambda {k}: '{XML_INDENT}<' || {k} || '>' || {} || '</' || {k} || '>' || chr(10)), '') || '</{XML_ROW}>' \
                 WHEN json_type({row}) = 'ARRAY' AND json_array_length({row}) > 0 \
                 THEN array_to_string(list_transform(json_extract({row}, '$[*]'), lambda {e}: '<{XML_ROW}>' || {} || '</{XML_ROW}>'), '') \
                 WHEN json_type({row}) IN ('VARCHAR', 'BIGINT', 'UBIGINT') THEN '<{XML_ROW}>' || {} || '</{XML_ROW}>' \
                 ELSE {unwritten} END",
                xml_scalar(&member),
                xml_scalar(e),
                xml_scalar(row),
            )
        }
        (DatabricksType::Variant, Some(_)) => {
            return Err(refused_function(
                TO_XML_NAME,
                "no rule writes TO_XML of a VARIANT with a rowTag".to_owned(),
            ));
        }
        (_, row_tag) => {
            let fields = written_struct(TO_XML_NAME, &value, "a struct or variant", xml_written)?;
            let tag = row_tag.unwrap_or_else(|| XML_ROW.to_owned());
            format!(
                "CASE WHEN {row} IS NULL THEN NULL ELSE {} END",
                xml_element(&tag, row, fields, 0)?
            )
        }
    };
    Ok(typed(bound(&value.sql, row, &body), DatabricksType::String))
}

/// The element name `map('rowTag', name)` gives TO_XML, a plain name; any other options are refused.
fn xml_row_tag(options: &Value) -> Result<String, Refusal> {
    let refused = || {
        refused_function(
            TO_XML_NAME,
            "no rule converts TO_XML with options other than a constant rowTag".to_owned(),
        )
    };
    let Some(("function", call)) = node_kind(options) else {
        return Err(refused());
    };
    if !call["name"]
        .as_str()
        .is_some_and(|name| name.eq_ignore_ascii_case("map"))
    {
        return Err(refused());
    }
    match call["args"].as_array().map(Vec::as_slice) {
        Some([key, tag]) => match (folded_text(key), folded_text(tag)) {
            (Folded::Text(key), Folded::Text(tag))
                if key == XML_ROW_TAG_OPTION && plain_name(&tag) =>
            {
                Ok(tag)
            }
            _ => Err(refused()),
        },
        _ => Err(refused()),
    }
}

/// Whether Databricks's XML writer writes a field of `data_type` as the recordings show: an integer, a string, a DOUBLE, a DATE, a TIMESTAMP, an array of integers or strings, or a struct of such fields.
fn xml_written(data_type: DatabricksType) -> bool {
    match data_type {
        DatabricksType::String
        | DatabricksType::Double
        | DatabricksType::Date
        | DatabricksType::Timestamp => true,
        DatabricksType::Struct(fields) => fields.iter().all(|field| xml_written(field.data_type)),
        DatabricksType::Array(element) => {
            element == Element::String || element.scalar().is_integral()
        }
        other => other.is_integral(),
    }
}

/// The XML element `name` of the struct `value` of `fields`, `depth` levels deep, as Databricks's XML writer writes it: a field named with [`XML_ATTRIBUTE_PREFIX`] as an attribute, every other field on its own line indented by depth, a NULL field and a NULL array element left out, and an element left with no line written `<name/>`. Element text escapes `&` and `<`; text holding a control character or `]]>`, a NULL attribute, a string attribute XML would escape, and attributes on an element left with no line raise the recording error.
fn xml_element(
    name: &str,
    value: &str,
    fields: &[StructField],
    depth: usize,
) -> Result<String, Refusal> {
    let unwritten = &raised(DOCUMENT_RECORDING_ERROR);
    let inner = XML_INDENT.repeat(depth + 1);
    let mut attributes: Vec<String> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    for field in fields {
        let member = format!("struct_extract({value}, {})", quoted_text(field.name));
        if let Some(attribute) = field.name.strip_prefix(XML_ATTRIBUTE_PREFIX) {
            if field.name == XML_VALUE_TAG || !plain_name(attribute) {
                return Err(xml_name_refused(field.name));
            }
            let text = match field.data_type {
                DatabricksType::String => format!(
                    "CASE WHEN regexp_matches({member}, '{XML_ESCAPED}') THEN {unwritten} ELSE {member} END"
                ),
                data_type if data_type.is_integral() => format!("CAST({member} AS VARCHAR)"),
                other => {
                    return Err(refused_function(
                        TO_XML_NAME,
                        format!("no rule writes an XML attribute of {}", other.name()),
                    ));
                }
            };
            attributes.push(format!(
                "' {attribute}=\"' || CASE WHEN {member} IS NULL THEN {unwritten} ELSE {text} END || '\"'"
            ));
            continue;
        }
        if !plain_name(field.name) {
            return Err(xml_name_refused(field.name));
        }
        let field_name = field.name;
        let line = |text: &str| {
            format!("chr(10) || '{inner}<{field_name}>' || {text} || '</{field_name}>'")
        };
        let written = match field.data_type {
            DatabricksType::Struct(nested) => format!(
                "chr(10) || '{inner}' || {}",
                xml_element(field.name, &member, nested, depth + 1)?
            ),
            DatabricksType::Array(element) => {
                let e = format!("{LAMBDA_ELEMENT}{depth}");
                lines.push(format!(
                    "array_to_string(list_transform(list_filter({member}, lambda {e}: {e} IS NOT NULL), \
                     lambda {e}: {}), '')",
                    line(&xml_text(&e, element.scalar(), unwritten))
                ));
                continue;
            }
            data_type => line(&xml_text(&member, data_type, unwritten)),
        };
        lines.push(format!(
            "CASE WHEN {member} IS NULL THEN NULL ELSE {written} END"
        ));
    }
    let attributes = match attributes.is_empty() {
        true => String::new(),
        false => format!(" || {}", attributes.join(" || ")),
    };
    let children = match lines.is_empty() {
        true => "''".to_owned(),
        false => format!("concat({})", lines.join(", ")),
    };
    let empty = match attributes.is_empty() {
        true => format!("'<{name}/>'"),
        false => unwritten.to_owned(),
    };
    let c = format!("{LAMBDA_TEXT}{depth}");
    Ok(bound(
        &children,
        &c,
        &format!(
            "CASE WHEN {c} = '' THEN {empty} \
             ELSE '<{name}'{attributes} || '>' || {c} || chr(10) || '{}</{name}>' END",
            XML_INDENT.repeat(depth)
        ),
    ))
}

/// The XML text of `value`, of a type [`xml_written`] admits that is no array or struct: a string with `&` and `<` escaped, raising `unwritten` for a control character or `]]>`; a DOUBLE as `double_text` writes it; a TIMESTAMP as `zulu_timestamp_text` writes it; anything else as DuckDB writes it. A DATE or TIMESTAMP outside years 1 to 9999 raises, through `year_written`.
fn xml_text(value: &str, data_type: DatabricksType, unwritten: &str) -> String {
    match data_type {
        DatabricksType::String => format!(
            "CASE WHEN regexp_matches({value}, '{XML_UNWRITTEN_TEXT}') THEN {unwritten} \
             ELSE replace(replace({value}, '&', '&amp;'), '<', '&lt;') END"
        ),
        DatabricksType::Double => double_text(value),
        DatabricksType::Timestamp => year_written(
            value,
            &format!("year({value} AT TIME ZONE 'UTC')"),
            &zulu_timestamp_text(value, unwritten),
        ),
        DatabricksType::Date => year_written(
            value,
            &format!("year({value})"),
            &format!("CAST({value} AS VARCHAR)"),
        ),
        _ => format!("CAST({value} AS VARCHAR)"),
    }
}

/// The refusal of a struct field whose name Databricks's XML writer writes otherwise than as a plain element or attribute.
fn xml_name_refused(name: &str) -> Refusal {
    refused_function(
        TO_XML_NAME,
        format!("no rule writes the struct field `{name}` as an XML element or attribute"),
    )
}

/// The XML text of the JSON scalar `value`: a whole number as written, a string XML need not escape as it is; anything else raises.
fn xml_scalar(value: &str) -> String {
    let text = format!("json_extract_string({value}, '$')");
    format!(
        "CASE WHEN json_type({value}) IN ('BIGINT', 'UBIGINT') THEN {text} \
         WHEN json_type({value}) = 'VARCHAR' AND NOT regexp_matches({text}, '{XML_ESCAPED}') THEN {text} \
         ELSE {} END",
        raised(DOCUMENT_RECORDING_ERROR)
    )
}
