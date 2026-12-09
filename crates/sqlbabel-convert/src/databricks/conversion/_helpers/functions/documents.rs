//! CSV and XML text: FROM_CSV, TO_CSV and SCHEMA_OF_CSV of one plain line, and TO_XML of a struct or VARIANT, as Databricks reads and writes them. A value no recording shows Databricks reading or writing raises.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::{bound, quoted_text, typed};
use crate::databricks::conversion::_helpers::functions::jsons::{
    field_pairs, struct_value, textual,
};
use crate::databricks::conversion::_helpers::functions::structs::struct_type;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::databricks::conversion::_helpers::support::typing::{
    Folded, folded_text, schema_struct,
};
use crate::databricks::conversion::constants::{
    CSV_PLAIN_FIELD, DOCUMENT_RECORDING_ERROR, FROM_CSV_NAME, JSON_WHOLE_NUMBER, LAMBDA_DOCUMENT,
    LAMBDA_ELEMENT, LAMBDA_KEY, LAMBDA_TEXT, SCHEMA_OF_CSV_NAME, SCHEMA_PLAIN_NAME,
    STRING_FUNCTION_RULE, TO_CSV_NAME, TO_XML_NAME, XML_ESCAPED, XML_INDENT, XML_ROW,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted, StructField};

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

/// `FROM_CSV(text, schema)` with a literal schema of integer and string fields: one line of exactly as many plain fields as the schema, an empty string field read as NULL. A quoted, blank-edged or malformed field, an empty integer, or another number of fields raises.
fn from_csv(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [text, schema] = args else {
        return Err(refused_function(
            FROM_CSV_NAME,
            "no rule converts FROM_CSV with options or without a schema".to_owned(),
        ));
    };
    let fields = schema_struct(FROM_CSV_NAME, schema, plain_type)?;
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
    let data_type = struct_type(&field_pairs(fields));
    let parts = LAMBDA_ELEMENT;
    let unread = raised(DOCUMENT_RECORDING_ERROR);
    let values: Vec<String> = (1..)
        .zip(fields)
        .map(|(at, field)| {
            let part = format!("{parts}[{at}]");
            match field.data_type {
                DatabricksType::String => format!(
                    "CASE WHEN {part} = '' THEN NULL WHEN regexp_full_match({part}, '{CSV_PLAIN_FIELD}') \
                     THEN {part} ELSE {unread} END"
                ),
                data_type => {
                    let read = format!("TRY_CAST({part} AS {})", data_type.duckdb_name());
                    format!(
                        "CASE WHEN regexp_full_match({part}, '{JSON_WHOLE_NUMBER}') AND {read} IS NOT NULL \
                         THEN {read} ELSE {unread} END"
                    )
                }
            }
        })
        .collect();
    let line = format!(
        "CASE WHEN len({parts}) <> {} THEN {unread} ELSE {} END",
        fields.len(),
        struct_value(fields, &values)
    );
    let t = LAMBDA_TEXT;
    let body = format!(
        "CASE WHEN {t} IS NULL THEN NULL ELSE {} END",
        bound(&format!("string_split({t}, ',')"), parts, &line)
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

/// `TO_CSV(struct)` of integer and string fields: one line, an empty string written `""`; a NULL field, or a string Databricks would quote or that has blanks at an edge, raises.
fn to_csv(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = args else {
        return Err(refused_function(
            TO_CSV_NAME,
            "no rule converts TO_CSV with options".to_owned(),
        ));
    };
    let value = expression(value, site)?;
    let fields = written_struct(TO_CSV_NAME, &value, "a struct")?;
    let row = LAMBDA_DOCUMENT;
    let unwritten = raised(DOCUMENT_RECORDING_ERROR);
    let parts: Vec<String> = fields
        .iter()
        .map(|field| {
            let member = format!("struct_extract({row}, {})", quoted_text(field.name));
            match field.data_type {
                DatabricksType::String => format!(
                    "CASE WHEN {member} = '' THEN '\"\"' WHEN regexp_full_match({member}, '{CSV_PLAIN_FIELD}') \
                     THEN {member} ELSE {unwritten} END"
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

/// The fields of `value`, a struct of integer and string fields that `name` writes; Databricks rejects anything but `accepted`.
fn written_struct(
    name: &str,
    value: &Emitted,
    accepted: &str,
) -> Result<&'static [StructField], Refusal> {
    match value.data_type {
        DatabricksType::Struct(fields)
            if fields.iter().all(|field| plain_type(field.data_type)) =>
        {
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

/// `SCHEMA_OF_CSV(text)` of a constant line: `STRUCT<_c0: T, ...>`, each field INT for a whole number INT holds, DOUBLE for a plain decimal, STRING for letters that name no boolean or special number. Databricks rejects text that is no constant; any other field is refused, as no recording shows how Databricks infers it.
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
    let mut types: Vec<String> = Vec::new();
    for (at, field) in line.split(',').enumerate() {
        let Some(name) = csv_type(field) else {
            return Err(refused_function(
                SCHEMA_OF_CSV_NAME,
                "no rule infers a CSV field other than a whole number, a plain decimal or letters"
                    .to_owned(),
            ));
        };
        types.push(format!("_c{at}: {name}"));
    }
    Ok(typed(
        quoted_text(&format!("STRUCT<{}>", types.join(", "))),
        DatabricksType::String,
    ))
}

/// The type Databricks's CSV inference gives `field`, `None` where no recording shows it.
fn csv_type(field: &str) -> Option<&'static str> {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let unsigned = field.strip_prefix('-').unwrap_or(field);
    if digits(unsigned) {
        return match field.parse::<i32>() {
            Ok(_) => Some("INT"),
            Err(_) => None,
        };
    }
    if let Some((whole, fraction)) = unsigned.split_once('.')
        && digits(whole)
        && digits(fraction)
    {
        return Some("DOUBLE");
    }
    let special = ["true", "false", "nan", "inf", "infinity", "null"];
    let letters = !field.is_empty() && field.bytes().all(|byte| byte.is_ascii_alphabetic());
    (letters && !special.contains(&field.to_ascii_lowercase().as_str())).then_some("STRING")
}

/// `TO_XML(value)` of a struct of integer and string fields or a VARIANT, in a `ROW` element as Databricks writes it: a struct's fields on indented lines; a VARIANT object's fields in key order, an array's elements each in a row of its own, a string or whole number as the row's text. A NULL field, a string XML escapes, and any other VARIANT value raise.
fn to_xml(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = args else {
        return Err(refused_function(
            TO_XML_NAME,
            "no rule converts TO_XML with options".to_owned(),
        ));
    };
    let value = expression(value, site)?;
    let row = LAMBDA_DOCUMENT;
    let unwritten = raised(DOCUMENT_RECORDING_ERROR);
    let line = |name: &str, text: &str| {
        format!("'{XML_INDENT}<{name}>' || {text} || '</{name}>' || chr(10)")
    };
    let body = match value.data_type {
        DatabricksType::Variant => {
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
        _ => {
            let fields = written_struct(TO_XML_NAME, &value, "a struct or variant")?;
            let lines: Vec<String> = fields
                .iter()
                .map(|field| {
                    let member = format!("struct_extract({row}, {})", quoted_text(field.name));
                    let text = match field.data_type {
                        DatabricksType::String => format!(
                            "CASE WHEN regexp_matches({member}, '{XML_ESCAPED}') THEN {unwritten} ELSE {member} END"
                        ),
                        _ => format!("CAST({member} AS VARCHAR)"),
                    };
                    let text =
                        format!("CASE WHEN {member} IS NULL THEN {unwritten} ELSE {text} END");
                    line(field.name, &text)
                })
                .collect();
            format!(
                "CASE WHEN {row} IS NULL THEN NULL ELSE '<{XML_ROW}>' || chr(10) || {} || '</{XML_ROW}>' END",
                lines.join(" || ")
            )
        }
    };
    Ok(typed(bound(&value.sql, row, &body), DatabricksType::String))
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
