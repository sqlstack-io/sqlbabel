//! JSON getters over JSON text: NULL where Databricks cannot read the text or path as asked, raising for any other text, which no recording shows; and `text:path`, which reads JSON text DuckDB reads alike.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::semi_structured::constants::JSON_FIDELITY;
use sqlbabel_blocks::semi_structured::main::json_guarded::json_guarded;
use sqlbabel_blocks::semi_structured::models::{JsonCheck, PathStep};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::{bound, quoted_text, typed};
use crate::databricks::conversion::_helpers::functions::maps::checked_keys;
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::_helpers::functions::structs::{
    date_text, double_text, struct_type, zulu_timestamp_text,
};
use crate::databricks::conversion::_helpers::functions::variants::{
    unstarted, variant_object, variant_text,
};
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside_function, refused, refused_function,
    string_literal, understood,
};
use crate::databricks::conversion::_helpers::support::typing::{Folded, folded_text, schema_type};
use crate::databricks::conversion::constants::{
    FUNCTION_KIND, JSON_EXTRACT_KIND, JSON_RECORDING_ERROR, LAMBDA_DOCUMENT, LAMBDA_ELEMENT,
    LAMBDA_JSON, LAMBDA_KEY, LAMBDA_TEXT, VARIANT_RULE,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted, StructField};
use crate::databricks::text_formats::constants::{
    FROM_JSON_NAME, JAVA_PLAIN_DECIMAL_SCALE, JSON_ARRAY_UNREAD, JSON_BLANK, JSON_EXPONENT_TEXT,
    JSON_LENIENT_START, JSON_OBJECT_UNREAD, JSON_PATH_READ, JSON_RESPELLED_TEXT, JSON_UNWRITTEN,
    JSON_WHOLE_NUMBER, SCHEMA_OF_JSON_NAME, SCHEMA_PLAIN_NAME, TEXT_LENIENT_DATE,
    TEXT_LOCAL_TIMESTAMP, TO_JSON_NAME, VARIANT_PLAIN_DECIMAL,
};
use crate::databricks::text_formats::main::_json_text_schema::json_text_schema;

/// What FROM_JSON in FAILFAST mode raises through `error()` for a field its type cannot hold, which Databricks reports as a malformed record; the message starts as DuckDB's JSON parse errors do, so it counts as the same kind of error.
const MALFORMED_RECORD_ERROR: &str = "Malformed JSON record in FROM_JSON's FAILFAST mode: a field holds a value its type cannot hold";

/// The rewrite of the JSON function `name`, `None` when none handles it.
pub(crate) fn json_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "GET_JSON_OBJECT" => json_object,
        "JSON_OBJECT_KEYS" => |values| {
            unread(
                values,
                JSON_OBJECT_UNREAD,
                Element::of(DatabricksType::String).map(DatabricksType::Array),
            )
        },
        "JSON_ARRAY_LENGTH" => {
            |values| unread(values, JSON_ARRAY_UNREAD, Some(DatabricksType::Int))
        }
        _ => return None,
    };
    Some(rewrite)
}

/// The JSON text function `name` of `args`, FROM_JSON, TO_JSON or SCHEMA_OF_JSON; `None` for any other name.
pub(crate) fn json_call(
    name: &str,
    args: &[Value],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let convert: fn(&[Value], Site<'_>) -> Result<Emitted, Refusal> = match name {
        FROM_JSON_NAME => from_json,
        TO_JSON_NAME => to_json,
        SCHEMA_OF_JSON_NAME => schema_of_json,
        _ => return None,
    };
    let _rule = site.log.rule(VARIANT_RULE);
    Some(convert(args, site))
}

/// `FROM_JSON(text, schema [, options])` with a literal schema of fields [`json_readable`] admits: a JSON object's fields by exact name, NULL where absent, held only in another case, null or failed as [`json_field`] says, beside the fields that read; text that starts no JSON value, and a top-level array holding no object, give a struct of NULLs, as Databricks's permissive reading does, and empty text NULL. With the option `mode` FAILFAST, a field that fails raises Databricks's malformed-record error instead. Text of only spaces, other JSON than an object, any other value a field's type cannot hold, and FAILFAST of text a permissive reading gives NULLs for raise, as no recording shows how Databricks reads them.
fn from_json(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let (text, schema, failfast) = match args {
        [text, schema] => (text, schema, false),
        [text, schema, options] => (text, schema, fails_fast(options)?),
        _ => {
            return Err(refused_function(
                FROM_JSON_NAME,
                "no rule converts FROM_JSON without a schema".to_owned(),
            ));
        }
    };
    let data_type = schema_type(FROM_JSON_NAME, schema, json_readable, true)?;
    let text = expression(text, site)?;
    if !textual(&text) {
        return Err(outside_function(
            FROM_JSON_NAME,
            format!(
                "Databricks rejects FROM_JSON of {}: it reads only STRING",
                text.data_type.name()
            ),
        ));
    }
    site.log
        .divergence(JSON_FIDELITY, &format!("fn:{FROM_JSON_NAME}"));
    let fields = match data_type {
        DatabricksType::Struct(fields) => fields,
        DatabricksType::Array(element) => {
            return Ok(collection_read(&text, data_type, element, site));
        }
        DatabricksType::Map(_, item) => return Ok(collection_read(&text, data_type, item, site)),
        other => {
            return Err(refused_function(
                FROM_JSON_NAME,
                format!("no rule reads {FROM_JSON_NAME} into {}", other.name()),
            ));
        }
    };
    let data_type = struct_type(&field_pairs(fields));
    let d = LAMBDA_DOCUMENT;
    let reads: Vec<Vec<PathStep>> = fields
        .iter()
        .map(|field| vec![PathStep::Key(field.name.to_owned())])
        .collect();
    let field_path = |field: &StructField| format!("'$.\"{}\"'", field.name);
    let kind = |field: &StructField| format!("json_type({d}, {})", field_path(field));
    let t = LAMBDA_TEXT;
    let exponents = format!("regexp_matches({t}, '{JSON_EXPONENT_TEXT}')");
    let readings: Vec<(String, String, String)> = fields
        .iter()
        .map(|field| {
            json_field(
                &kind(field),
                &format!("json_extract({d}, {})", field_path(field)),
                field.data_type,
                &exponents,
            )
        })
        .collect();
    let any = |pick: fn(&(String, String, String)) -> &String| {
        readings
            .iter()
            .map(|reading| format!("({})", pick(reading)))
            .collect::<Vec<_>>()
            .join(" OR ")
    };
    let nulls = struct_value(fields, &vec!["NULL".to_owned(); fields.len()]);
    let values: Vec<String> = readings.iter().map(|(value, _, _)| value.clone()).collect();
    let unread_nulls = match failfast {
        true => raised(&format!(
            "{JSON_FIDELITY}: FROM_JSON in FAILFAST mode of a record a permissive reading gives NULLs for, which no recording shows Databricks reading"
        )),
        false => nulls.clone(),
    };
    let failed = match failfast {
        true => any(|reading| &reading.1),
        false => "false".to_owned(),
    };
    let malformed = format!("error({})", quoted_text(MALFORMED_RECORD_ERROR));
    let object = format!(
        "CASE WHEN json_type({d}) = 'ARRAY' AND json_array_length({d}) > 0 AND NOT list_contains(json_type({d}, '$[*]'), 'OBJECT') THEN {unread_nulls} \
         WHEN json_type({d}) <> 'OBJECT' THEN {other} \
         WHEN {unsure} THEN {unsure_raise} WHEN {failed} THEN {malformed} ELSE {read} END",
        other = raised(&format!(
            "{JSON_FIDELITY}: FROM_JSON of JSON other than an object, which no recording shows Databricks reading"
        )),
        unsure = any(|reading| &reading.2),
        unsure_raise = raised(&format!(
            "{JSON_FIDELITY}: FROM_JSON of a field holding JSON no recording shows Databricks reading as its type"
        )),
        read = struct_value(fields, &values),
    );
    let body = format!(
        "CASE WHEN {t} IS NULL OR {t} = '' THEN NULL \
         WHEN regexp_full_match({t}, '{JSON_BLANK}') THEN {blank} \
         WHEN json_valid({t}) THEN {object} \
         WHEN {unstarted} THEN {unread_nulls} ELSE {prefix} END",
        blank = raised(&format!(
            "{JSON_FIDELITY}: FROM_JSON of text of only spaces, which no recording shows Databricks reading"
        )),
        object = bound(
            &json_guarded(
                t,
                false,
                JsonCheck::Jackson(Some(reads.as_slice())),
                site.log
            ),
            d,
            &object
        ),
        unstarted = unstarted(t),
        prefix = raised(&format!(
            "{JSON_FIDELITY}: text DuckDB does not read as JSON, of which Databricks may read a leading value"
        )),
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

/// Whether FROM_JSON's `options`, `map('mode', mode)` of a constant mode, ask for FAILFAST rather than PERMISSIVE; any other options are refused.
fn fails_fast(options: &Value) -> Result<bool, Refusal> {
    let refusal = || {
        refused_function(
            FROM_JSON_NAME,
            "no rule converts FROM_JSON options other than map('mode', 'PERMISSIVE' or 'FAILFAST')"
                .to_owned(),
        )
    };
    let Some((FUNCTION_KIND, call)) = node_kind(options) else {
        return Err(refusal());
    };
    let mapped = call
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|name| name.eq_ignore_ascii_case("MAP"));
    let Some([key, mode]) = call
        .get("args")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .filter(|_| mapped)
    else {
        return Err(refusal());
    };
    match (string_literal(key), string_literal(mode)) {
        (Some(key), Some(mode)) if key.eq_ignore_ascii_case("mode") => {
            match mode.to_ascii_uppercase().as_str() {
                "FAILFAST" => Ok(true),
                "PERMISSIVE" => Ok(false),
                _ => Err(refusal()),
            }
        }
        _ => Err(refusal()),
    }
}

/// FROM_JSON of `text` into a top-level ARRAY or a MAP from STRING, `data_type`, of `item` elements or values: NULL for NULL text, JSON null, or JSON of the other shape, as the recordings show; an object repeating a top-level key reads as NULL into an ARRAY, as recorded, and raises into a MAP, which Databricks reads with every entry and a DuckDB MAP cannot hold; each element or value read as [`json_field`] reads a field, raising where it reads none; any other text raises, as no recording shows how Databricks reads it.
fn collection_read(
    text: &Emitted,
    data_type: DatabricksType,
    item: Element,
    site: Site<'_>,
) -> Emitted {
    let (d, t, e) = (LAMBDA_DOCUMENT, LAMBDA_TEXT, LAMBDA_ELEMENT);
    let map = matches!(data_type, DatabricksType::Map(..));
    let (shape, other, path) = match map {
        true => ("OBJECT", "ARRAY", "$.*"),
        false => ("ARRAY", "OBJECT", "$[*]"),
    };
    let exponents = format!("regexp_matches({t}, '{JSON_EXPONENT_TEXT}')");
    let (value, _, _) = json_field(&format!("json_type({e})"), e, item.scalar(), &exponents);
    let items = format!("json_extract({d}, '{path}')");
    let unread = format!(
        "coalesce(list_bool_or(list_transform({items}, lambda {e}: json_type({e}) <> 'NULL' AND ({value}) IS NULL)), false)"
    );
    let values = format!("list_transform({items}, lambda {e}: {value})");
    let read = match map {
        true => format!("map(json_keys({d}), {values})"),
        false => values,
    };
    let document = format!(
        "CASE WHEN json_type({d}) IN ('NULL', '{other}') THEN NULL \
         WHEN json_type({d}) <> '{shape}' THEN {scalar} \
         WHEN {unread} THEN {unread_raise} ELSE {read} END",
        scalar = raised(&format!(
            "{JSON_FIDELITY}: FROM_JSON of a JSON scalar into an array or map, which no recording shows Databricks reading"
        )),
        unread_raise = raised(&format!(
            "{JSON_FIDELITY}: FROM_JSON of an element holding JSON no recording shows Databricks reading as its type"
        )),
    );
    let check = match map {
        true => JsonCheck::Jackson(None),
        false => JsonCheck::JacksonArray,
    };
    let body = format!(
        "CASE WHEN {t} IS NULL THEN NULL \
         WHEN json_valid({t}) AND NOT regexp_full_match({t}, '{JSON_BLANK}') THEN {document} ELSE {other_text} END",
        document = bound(&json_guarded(t, false, check, site.log), d, &document),
        other_text = raised(&format!(
            "{JSON_FIDELITY}: FROM_JSON of text that is no JSON into an array or map, which no recording shows Databricks reading"
        )),
    );
    typed(
        format!(
            "CAST({} AS {})",
            bound(&text.sql, t, &body),
            data_type.duckdb_name()
        ),
        data_type,
    )
}

/// Whether FROM_JSON reads a field of `data_type`: a scalar [`scalar_readable`] admits, an ARRAY of integers, a MAP from STRING to integers, or a STRUCT of such scalars.
fn json_readable(data_type: DatabricksType) -> bool {
    match data_type {
        DatabricksType::Array(element) => element.scalar().is_integral(),
        DatabricksType::Map(Element::String, item) => item.scalar().is_integral(),
        DatabricksType::Struct(fields) => {
            fields.iter().all(|field| scalar_readable(field.data_type))
        }
        data_type => scalar_readable(data_type),
    }
}

/// Whether FROM_JSON reads a scalar field of `data_type`: an integer, a boolean, a string, a DOUBLE, a DATE or a TIMESTAMP.
fn scalar_readable(data_type: DatabricksType) -> bool {
    data_type.is_integral()
        || matches!(
            data_type,
            DatabricksType::Boolean
                | DatabricksType::String
                | DatabricksType::Double
                | DatabricksType::Date
                | DatabricksType::Timestamp
        )
}

/// A JSON field of `data_type`, given SQL for its JSON type, its JSON value and whether the text holds an exponent: its value, NULL where absent, null or unread; whether Databricks fails the field, keeping the object's other fields, as it does for a string or a fraction in an integer field or a string or number in a BOOLEAN field; and whether no recording shows how Databricks reads the field, as for any other value its type cannot hold. A DOUBLE reads a number or the text NaN, a DATE text of `yyyy-M-d`, and a TIMESTAMP text without a zone in the session's. A STRING field holding a decimal reads only from text without an exponent, as DuckDB writes the number without it; a STRING field holding other JSON reads as Jackson writes it back, compact: a whole number, a boolean, a plain decimal, or an object or array holding no fraction, exponent or escape.
fn json_field(
    kind: &str,
    value: &str,
    data_type: DatabricksType,
    exponents: &str,
) -> (String, String, String) {
    if let Some(nested) = nested_field(kind, value, data_type, exponents) {
        return nested;
    }
    let name = data_type.duckdb_name();
    let text = format!("json_extract_string({value}, '$')");
    let present = format!("({kind} IS NOT NULL AND {kind} <> 'NULL')");
    let (read, bad) = match data_type {
        DatabricksType::String => (
            format!(
                "CASE WHEN {kind} IN ('VARCHAR', 'BIGINT', 'UBIGINT', 'BOOLEAN') THEN {text} \
                 WHEN {kind} = 'DOUBLE' AND NOT {exponents} AND regexp_full_match({text}, '{VARIANT_PLAIN_DECIMAL}') THEN {text} \
                 WHEN {kind} IN ('OBJECT', 'ARRAY') AND NOT regexp_matches(CAST({value} AS VARCHAR), '{JSON_RESPELLED_TEXT}') \
                 THEN CAST({value} AS VARCHAR) END"
            ),
            "false".to_owned(),
        ),
        DatabricksType::Boolean => (
            format!("CASE WHEN {kind} = 'BOOLEAN' THEN CAST({text} AS BOOLEAN) END"),
            format!("{kind} IN ('VARCHAR', 'BIGINT', 'UBIGINT')"),
        ),
        DatabricksType::Double => (
            format!(
                "CASE WHEN {kind} IN ('DOUBLE', 'BIGINT', 'UBIGINT') THEN CAST({text} AS DOUBLE) \
                 WHEN {kind} = 'VARCHAR' AND {text} = 'NaN' THEN CAST('NaN' AS DOUBLE) END"
            ),
            "false".to_owned(),
        ),
        DatabricksType::Date => (
            format!(
                "CASE WHEN {kind} = 'VARCHAR' AND regexp_full_match({text}, '{TEXT_LENIENT_DATE}') THEN TRY_CAST({text} AS DATE) END"
            ),
            "false".to_owned(),
        ),
        DatabricksType::Timestamp => (
            format!(
                "CASE WHEN {kind} = 'VARCHAR' AND regexp_full_match({text}, '{TEXT_LOCAL_TIMESTAMP}') THEN TRY_CAST({text} AS TIMESTAMPTZ) END"
            ),
            "false".to_owned(),
        ),
        _ => (
            format!(
                "CASE WHEN {kind} IN ('BIGINT', 'UBIGINT') AND regexp_full_match({text}, '{JSON_WHOLE_NUMBER}') THEN TRY_CAST({text} AS {name}) END"
            ),
            format!("{kind} IN ('VARCHAR', 'DOUBLE')"),
        ),
    };
    let unsure = format!("{present} AND ({read}) IS NULL AND NOT {bad}");
    (read, bad, unsure)
}

/// A JSON field of an ARRAY or MAP of integers or a STRUCT of scalars, as [`json_field`] gives a field: an array read element by element, a map from an object's keys in order, a struct by its fields' exact names, NULL where absent or null. No recording shows Databricks failing a nested value, so a value of the other shape, an element, value or field that does not read, and an object repeating a key raise. `None` for any other type.
fn nested_field(
    kind: &str,
    value: &str,
    data_type: DatabricksType,
    exponents: &str,
) -> Option<(String, String, String)> {
    let e = format!("{LAMBDA_ELEMENT}_nested");
    let repeated = format!("len(json_keys({value})) <> len(list_distinct(json_keys({value})))");
    let unread = |items: &str, item: &str| {
        format!(
            "coalesce(list_bool_or(list_transform({items}, lambda {e}: json_type({e}) <> 'NULL' AND ({item}) IS NULL)), false)"
        )
    };
    let (shape, read, failed) = match data_type {
        DatabricksType::Array(element) => {
            let (item, _, _) =
                json_field(&format!("json_type({e})"), &e, element.scalar(), exponents);
            let items = format!("json_extract({value}, '$[*]')");
            (
                "ARRAY",
                format!("list_transform({items}, lambda {e}: {item})"),
                unread(&items, &item),
            )
        }
        DatabricksType::Map(Element::String, item) => {
            let (item, _, _) = json_field(&format!("json_type({e})"), &e, item.scalar(), exponents);
            let items = format!("json_extract({value}, '$.*')");
            (
                "OBJECT",
                format!("map(json_keys({value}), list_transform({items}, lambda {e}: {item}))"),
                format!("{repeated} OR {}", unread(&items, &item)),
            )
        }
        DatabricksType::Struct(fields) => {
            let mut reads: Vec<String> = Vec::new();
            let mut failures: Vec<String> = vec![repeated];
            for field in fields {
                let path = format!("'$.\"{}\"'", field.name);
                let (read, bad, unsure) = json_field(
                    &format!("json_type({value}, {path})"),
                    &format!("json_extract({value}, {path})"),
                    field.data_type,
                    exponents,
                );
                reads.push(read);
                failures.push(format!("({bad}) OR ({unsure})"));
            }
            (
                "OBJECT",
                struct_value(fields, &reads),
                failures.join(" OR "),
            )
        }
        _ => return None,
    };
    Some((
        format!("CASE WHEN {kind} = '{shape}' THEN {read} END"),
        "false".to_owned(),
        format!("({kind} IS NOT NULL AND {kind} <> 'NULL') AND ({kind} <> '{shape}' OR {failed})"),
    ))
}

/// The DuckDB struct of `values` named as `fields`, each cast to its field's type.
pub(crate) fn struct_value(fields: &[StructField], values: &[String]) -> String {
    let items: Vec<String> = fields
        .iter()
        .zip(values)
        .map(|(field, value)| {
            format!(
                "{}: CAST({value} AS {})",
                quoted_text(field.name),
                field.data_type.duckdb_name()
            )
        })
        .collect();
    format!("{{{}}}", items.join(", "))
}

/// The fields as name and type pairs, as [`struct_type`] takes them.
pub(crate) fn field_pairs(fields: &[StructField]) -> Vec<(String, DatabricksType)> {
    fields
        .iter()
        .map(|field| (field.name.to_owned(), field.data_type))
        .collect()
}

/// `TO_JSON(value)` of a struct, array, map or VARIANT: JSON as Databricks writes it, a struct without its NULL fields, a VARIANT with its keys in byte order, TO_VARIANT_OBJECT of a struct as [`variant_object`] writes it; a string holding a character in [`JSON_UNWRITTEN`] raises.
fn to_json(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = args else {
        return Err(refused_function(
            TO_JSON_NAME,
            "no rule converts TO_JSON with options".to_owned(),
        ));
    };
    if let Some((text, _)) = variant_object(value, site)? {
        return Ok(typed(text, DatabricksType::String));
    }
    if let Some(text) = map_of_arrays(value, site)? {
        site.log
            .divergence(JSON_FIDELITY, &format!("fn:{TO_JSON_NAME}"));
        return Ok(typed(text, DatabricksType::String));
    }
    let value = expression(value, site)?;
    let written = match value.data_type {
        DatabricksType::Variant => Some(variant_text(&value.sql, site.log)),
        DatabricksType::Struct(_)
        | DatabricksType::Array(_)
        | DatabricksType::StructArray(_)
        | DatabricksType::Map(..) => json_written(&value.sql, value.data_type, 0),
        DatabricksType::Null => None,
        other => {
            return Err(outside_function(
                TO_JSON_NAME,
                format!(
                    "Databricks rejects TO_JSON of {}: it writes only a struct, array, map or variant",
                    other.name()
                ),
            ));
        }
    };
    let written = written.ok_or_else(|| {
        refused_function(
            TO_JSON_NAME,
            format!(
                "no rule writes JSON of {} as Databricks does",
                value.data_type.name()
            ),
        )
    })?;
    site.log
        .divergence(JSON_FIDELITY, &format!("fn:{TO_JSON_NAME}"));
    Ok(typed(written, DatabricksType::String))
}

/// TO_JSON of `node` when it is MAP of string or integer keys and arrays of one scalar type, which no MAP type holds: the JSON object of each key and its array in insertion order, an integer key as a JSON string of its digits, a NULL array as null; a NULL or repeated key raises as MAP raises. `None` for any other node.
fn map_of_arrays(node: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
    let Some((FUNCTION_KIND, call)) = node_kind(node) else {
        return Ok(None);
    };
    let args: &[Value] = call
        .get("args")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    let named = call
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|name| name.eq_ignore_ascii_case("MAP"));
    if !named || args.is_empty() || !args.len().is_multiple_of(2) {
        return Ok(None);
    }
    let values = args
        .iter()
        .map(|arg| expression(arg, site))
        .collect::<Result<Vec<Emitted>, Refusal>>()?;
    let keys: Vec<&Emitted> = values.iter().step_by(2).collect();
    let arrays: Vec<&Emitted> = values.iter().skip(1).step_by(2).collect();
    let key_type = keys[0].data_type;
    let array_type = arrays[0].data_type;
    let keyed = (key_type == DatabricksType::String || key_type.is_integral())
        && keys.iter().all(|key| key.data_type == key_type);
    let scalar_array = matches!(array_type, DatabricksType::Array(element)
        if element.scalar().is_integral() || matches!(element, Element::Boolean | Element::String))
        && arrays.iter().all(|array| array.data_type == array_type);
    if !keyed || !scalar_array {
        return Ok(None);
    }
    let mut parts: Vec<String> = Vec::new();
    for (key, array) in keys.iter().zip(&arrays) {
        let Some(written) = json_written(&array.sql, array_type, 0) else {
            return Ok(None);
        };
        let key = match key_type {
            DatabricksType::String => json_string(&key.sql),
            _ => format!("'\"' || CAST({} AS VARCHAR) || '\"'", key.sql),
        };
        parts.push(format!("{key} || ':' || coalesce({written}, 'null')"));
    }
    let key_list: Vec<String> = keys.iter().map(|key| key.sql.clone()).collect();
    Ok(Some(checked_keys(
        &format!("[{}]", key_list.join(", ")),
        &format!("('{{' || {} || '}}')", parts.join(" || ',' || ")),
        DatabricksType::String,
    )))
}

/// `value` of `data_type` written as Databricks's JSON writer writes it: a DOUBLE as `double_text` writes it, NaN and Infinity quoted, a DECIMAL whose Java text is never scientific, a DATE, and a TIMESTAMP as `zulu_timestamp_text` writes it, quoted; an array of structs as a list of the structs' JSON; a map's integer keys as JSON strings of their digits; `None` for a type whose numbers, times or keys it may write otherwise; `depth` names nested lambda parameters apart.
pub(crate) fn json_written(value: &str, data_type: DatabricksType, depth: usize) -> Option<String> {
    let e = format!("{LAMBDA_ELEMENT}{depth}");
    let scalar = |element: Element, operand: &str| match element {
        Element::String => Some(json_string(operand)),
        Element::Null => Some("NULL".to_owned()),
        element if element.scalar().is_integral() || element == Element::Boolean => {
            Some(format!("CAST({operand} AS VARCHAR)"))
        }
        _ => None,
    };
    match data_type {
        DatabricksType::String => Some(json_string(value)),
        DatabricksType::Boolean => Some(format!("CAST({value} AS VARCHAR)")),
        data_type if data_type.is_integral() => Some(format!("CAST({value} AS VARCHAR)")),
        DatabricksType::Decimal { scale, .. } if scale <= JAVA_PLAIN_DECIMAL_SCALE => {
            Some(format!("CAST({value} AS VARCHAR)"))
        }
        DatabricksType::Double => {
            let text = double_text(value);
            Some(format!(
                "CASE WHEN isnan({value}) OR isinf({value}) THEN '\"' || {text} || '\"' ELSE {text} END"
            ))
        }
        DatabricksType::Date => Some(format!("'\"' || {} || '\"'", date_text(value))),
        DatabricksType::Timestamp => Some(format!(
            "'\"' || ({}) || '\"'",
            zulu_timestamp_text(value, &raised(JSON_RECORDING_ERROR))
        )),
        DatabricksType::Array(element) => Some(format!(
            "CASE WHEN {value} IS NULL THEN NULL ELSE '[' || array_to_string(list_transform({value}, \
             lambda {e}: coalesce({}, 'null')), ',') || ']' END",
            scalar(element, &e)?
        )),
        DatabricksType::Map(key, item) if key == Element::String || key.scalar().is_integral() => {
            let key = match key {
                Element::String => json_string(&format!("struct_extract({e}, 'key')")),
                _ => format!("'\"' || CAST(struct_extract({e}, 'key') AS VARCHAR) || '\"'"),
            };
            let item = scalar(item, &format!("struct_extract({e}, 'value')"))?;
            Some(format!(
                "CASE WHEN {value} IS NULL THEN NULL ELSE '{{' || array_to_string(list_transform(map_entries({value}), \
                 lambda {e}: {key} || ':' || coalesce({item}, 'null')), ',') || '}}' END"
            ))
        }
        DatabricksType::StructArray(fields) => Some(format!(
            "CASE WHEN {value} IS NULL THEN NULL ELSE '[' || array_to_string(list_transform({value}, \
             lambda {e}: coalesce({}, 'null')), ',') || ']' END",
            json_written(&e, DatabricksType::Struct(fields), depth + 1)?
        )),
        DatabricksType::Struct(fields) => {
            let mut parts: Vec<String> = Vec::new();
            for field in fields {
                if field.data_type == DatabricksType::Null {
                    continue;
                }
                let member = format!("struct_extract({value}, {})", quoted_text(field.name));
                let written = json_written(&member, field.data_type, depth + 1)?;
                let Ok(name) = serde_json::to_string(field.name) else {
                    return None;
                };
                parts.push(format!(
                    "CASE WHEN {member} IS NOT NULL THEN {} || {written} END",
                    quoted_text(&format!("{name}:"))
                ));
            }
            let parts = match parts.is_empty() {
                true => "''".to_owned(),
                false => format!("concat_ws(',', {})", parts.join(", ")),
            };
            Some(format!(
                "CASE WHEN {value} IS NULL THEN NULL ELSE '{{' || {parts} || '}}' END"
            ))
        }
        _ => None,
    }
}

/// The JSON string of `text`, raising for a character in [`JSON_UNWRITTEN`], whose escape no recording shows Databricks writing.
fn json_string(text: &str) -> String {
    format!(
        "CASE WHEN regexp_matches({text}, '{JSON_UNWRITTEN}') THEN {} ELSE CAST(to_json({text}) AS VARCHAR) END",
        raised(&format!(
            "{JSON_FIDELITY}: a string holding a character whose JSON escape no recording shows Databricks writing"
        ))
    )
}

/// `SCHEMA_OF_JSON(text)`: for constant text [`json_text_schema`] names, that schema; otherwise NULL for NULL, `STRING` for blank text, and the STRUCT Databricks infers from an object of scalars and arrays of one scalar type, its fields in byte order; text starting with what Databricks's lenient defaults may read (a single quote, a plus sign, NaN or infinity) raises loudly, and other text that starts no JSON value raises DuckDB's malformed-JSON error, as Databricks's reader raises. Any other JSON raises, as no recording shows how Databricks widens or names it.
fn schema_of_json(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [text] = args else {
        return Err(refused_function(
            SCHEMA_OF_JSON_NAME,
            "no rule converts SCHEMA_OF_JSON with options".to_owned(),
        ));
    };
    if let Folded::Text(json) = folded_text(text)
        && let Some(schema) = json_text_schema(&json)
    {
        site.log
            .divergence(JSON_FIDELITY, &format!("fn:{SCHEMA_OF_JSON_NAME}"));
        return Ok(typed(quoted_text(&schema), DatabricksType::String));
    }
    let text = expression(text, site)?;
    match text.data_type {
        DatabricksType::String => {}
        DatabricksType::Null => {
            return Err(refused_function(
                SCHEMA_OF_JSON_NAME,
                "no rule types SCHEMA_OF_JSON of a bare NULL".to_owned(),
            ));
        }
        other => {
            return Err(outside_function(
                SCHEMA_OF_JSON_NAME,
                format!(
                    "Databricks rejects SCHEMA_OF_JSON of {}: it reads only STRING",
                    other.name()
                ),
            ));
        }
    }
    site.log
        .divergence(JSON_FIDELITY, &format!("fn:{SCHEMA_OF_JSON_NAME}"));
    let (t, d) = (LAMBDA_TEXT, LAMBDA_DOCUMENT);
    let object = format!(
        "CASE WHEN json_type({d}) <> 'OBJECT' THEN {} ELSE {} END",
        raised(&format!(
            "{JSON_FIDELITY}: SCHEMA_OF_JSON of JSON other than an object, which no recording shows Databricks reading"
        )),
        object_schema(d, "STRUCT", |value| json_schema(value, false, false)),
    );
    let body = format!(
        "CASE WHEN {t} IS NULL THEN NULL \
         WHEN regexp_full_match({t}, '{JSON_BLANK}') THEN 'STRING' \
         WHEN json_valid({t}) THEN {object} \
         WHEN regexp_matches({t}, '{JSON_LENIENT_START}') THEN {prefix} \
         WHEN {unstarted} THEN CAST(json({t}) AS VARCHAR) ELSE {prefix} END",
        object = bound(
            &json_guarded(t, false, JsonCheck::Snowflake(None), site.log),
            d,
            &object
        ),
        unstarted = unstarted(t),
        prefix = raised(&format!(
            "{JSON_FIDELITY}: text DuckDB does not read as JSON, of which Databricks may read a leading value"
        )),
    );
    Ok(typed(bound(&text.sql, t, &body), DatabricksType::String))
}

/// The schema text of the JSON object `document`, `kind<name: type, ...>` with its fields in byte order, each field's type given by `field`; an empty object, a name Databricks would quote, or two names alike but for case raise.
pub(crate) fn object_schema(document: &str, kind: &str, field: impl Fn(&str) -> String) -> String {
    let k = LAMBDA_KEY;
    format!(
        "list_transform([json_keys({document})], lambda {k}s: CASE \
         WHEN len({k}s) = 0 THEN {empty} \
         WHEN len(list_distinct(list_transform({k}s, lambda {k}: lower({k})))) <> len({k}s) THEN {cased} \
         WHEN NOT list_bool_and(list_transform({k}s, lambda {k}: regexp_full_match({k}, '{SCHEMA_PLAIN_NAME}') AND NOT regexp_full_match({k}, '[0-9]+'))) THEN {quoted} \
         ELSE '{kind}<' || array_to_string(list_transform(list_sort({k}s), lambda {k}: {k} || ': ' || {typed}), ', ') || '>' END)[1]",
        empty = raised(&format!(
            "{JSON_FIDELITY}: the schema of an empty object, which no recording shows Databricks writing"
        )),
        cased = raised(&format!(
            "{JSON_FIDELITY}: the schema of an object holding two fields alike but for case, which Databricks may merge"
        )),
        quoted = raised(&format!(
            "{JSON_FIDELITY}: the schema of an object holding a field Databricks quotes, which no recording shows"
        )),
        typed = field(&format!("json_extract({document}, '$.\"' || {k} || '\"')")),
    )
}

/// The type Databricks's JSON schema inference gives the JSON `value`: BIGINT, STRING, BOOLEAN, or an ARRAY of one of those types; with `variant`, as SCHEMA_OF_VARIANT names them, VOID for null, and with `decimals` also `DECIMAL(p,s)` for a plain decimal of up to nine whole and five fraction digits, its whole part not zero, as its text spells it. Any other value, null included without `variant`, raises, as no recording shows how Databricks names or widens it.
pub(crate) fn json_schema(value: &str, variant: bool, decimals: bool) -> String {
    let text = format!("json_extract_string({value}, '$')");
    let decimal = match decimals {
        true => format!(
            "WHEN json_type({value}) = 'DOUBLE' AND regexp_full_match({text}, '{VARIANT_PLAIN_DECIMAL}') THEN \
             'DECIMAL(' || length(replace(replace({text}, '-', ''), '.', '')) || ',' || length(split_part({text}, '.', 2)) || ')' "
        ),
        false => String::new(),
    };
    let null = match variant {
        true => "'VOID'".to_owned(),
        false => raised(&format!(
            "{JSON_FIDELITY}: the schema of a JSON null, which no recording shows Databricks naming"
        )),
    };
    format!(
        "CASE WHEN json_type({value}) IN ('BIGINT', 'UBIGINT') AND TRY_CAST(json_extract_string({value}, '$') AS BIGINT) IS NOT NULL THEN 'BIGINT' \
         WHEN json_type({value}) = 'VARCHAR' THEN 'STRING' \
         WHEN json_type({value}) = 'BOOLEAN' THEN 'BOOLEAN' \
         WHEN json_type({value}) = 'NULL' THEN {null} {decimal}\
         WHEN json_type({value}) = 'ARRAY' AND json_array_length({value}) > 0 THEN \
         list_transform([list_distinct(list_transform(json_extract({value}, '$[*]'), lambda {e}: CASE \
         WHEN json_type({e}) IN ('BIGINT', 'UBIGINT') AND TRY_CAST(json_extract_string({e}, '$') AS BIGINT) IS NOT NULL THEN 'BIGINT' \
         WHEN json_type({e}) = 'VARCHAR' THEN 'STRING' WHEN json_type({e}) = 'BOOLEAN' THEN 'BOOLEAN' ELSE 'OTHER' END))], \
         lambda {e}s: CASE WHEN len({e}s) = 1 AND {e}s[1] <> 'OTHER' THEN 'ARRAY<' || {e}s[1] || '>' ELSE {mixed} END)[1] \
         ELSE {other} END",
        e = LAMBDA_ELEMENT,
        mixed = raised(&format!(
            "{JSON_FIDELITY}: the schema of an array holding other than values of one scalar type, which Databricks widens by its own rules"
        )),
        other = raised(&format!(
            "{JSON_FIDELITY}: the schema of a value no recording shows Databricks naming"
        )),
    )
}

/// Whether the argument is text, or the untyped NULL.
pub(crate) fn textual(value: &Emitted) -> bool {
    matches!(
        value.data_type,
        DatabricksType::String | DatabricksType::Null
    )
}

/// `GET_JSON_OBJECT(json, path)`: NULL for a NULL argument or a path Spark's JSON path parser rejects, as not starting with `$`; any other path raises.
fn json_object(values: &[Emitted]) -> Option<Emitted> {
    let [json, path] = values else { return None };
    if !textual(json) || !textual(path) {
        return None;
    }
    let data_type = DatabricksType::String;
    Some(typed(
        format!(
            "(CASE WHEN {json} IS NULL OR {path} IS NULL OR NOT regexp_matches({path}, '{JSON_PATH_READ}') \
             THEN CAST(NULL AS VARCHAR) ELSE CAST(error('{JSON_RECORDING_ERROR}') AS VARCHAR) END)",
            json = json.sql,
            path = path.sql,
        ),
        data_type,
    ))
}

/// JSON_OBJECT_KEYS or JSON_ARRAY_LENGTH of `json`: NULL for NULL or for text whose first token cannot open the object or array asked for, matched by `unread`; any other text raises.
fn unread(values: &[Emitted], unread: &str, data_type: Option<DatabricksType>) -> Option<Emitted> {
    let [json] = values else { return None };
    let data_type = data_type?;
    if !textual(json) {
        return None;
    }
    Some(typed(unread_sql(&json.sql, unread, data_type), data_type))
}

/// `json` as `data_type`: NULL for NULL or for text whose first token cannot open an object, as [`unread`] reads it.
pub(crate) fn object_unread(json: &str, data_type: DatabricksType) -> String {
    unread_sql(json, JSON_OBJECT_UNREAD, data_type)
}

/// `json` as `data_type`: NULL for NULL or for text `unread` matches; any other text raises.
fn unread_sql(json: &str, unread: &str, data_type: DatabricksType) -> String {
    let name = data_type.duckdb_name();
    format!(
        "(CASE WHEN {json} IS NULL OR regexp_full_match({json}, '{unread}') THEN CAST(NULL AS {name}) \
         ELSE CAST(error('{JSON_RECORDING_ERROR}') AS {name}) END)"
    )
}

/// `variant:path` of a VARIANT: the VARIANT the path finds, as [`walked`] walks it, NULL where it finds nothing. `text:path` of JSON text, as Databricks reads it into a STRING: a string unquoted, a number or boolean as written, an object or array as its JSON, and NULL for a JSON null, a field or element the text lacks, or text that starts no JSON value. Text DuckDB might read differently raises, as PARSE_JSON's guards decide; so does a field written without brackets that the object holds only in another case, which Databricks reads without case or rejects as ambiguous, and `[*]` other than last or over other than an array of two or more values none an array or null, which Databricks flattens otherwise.
pub(crate) fn json_path(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let extract = understood(
        payload,
        JSON_EXTRACT_KIND,
        &["this", "expression", "variant_extract"],
    )?;
    let _rule = site.log.rule(VARIANT_RULE);
    let refuse = |reason: &str| refused(JSON_EXTRACT_KIND, reason.to_owned());
    if field(extract, "variant_extract").pointer("/boolean/value") != Some(&Value::Bool(true)) {
        return Err(refuse(
            "no rule reads a JSON path written other than as `text:path`",
        ));
    }
    let text = expression(field(extract, "this"), site)?;
    if text.data_type == DatabricksType::Variant {
        site.log
            .divergence(JSON_FIDELITY, &format!("node:{JSON_EXTRACT_KIND}"));
        let found = walked(text.sql, field(extract, "expression"))?;
        return Ok(typed(found, DatabricksType::Variant));
    }
    if text.data_type != DatabricksType::String {
        return Err(refuse(&format!(
            "no rule reads a JSON path of {}",
            text.data_type.name()
        )));
    }
    site.log
        .divergence(JSON_FIDELITY, &format!("node:{JSON_EXTRACT_KIND}"));
    let start = format!(
        "(CASE WHEN {t} IS NULL THEN CAST(NULL AS JSON) WHEN json_valid({t}) THEN {guarded} \
         WHEN {unstarted} THEN CAST(NULL AS JSON) ELSE {raise} END)",
        t = text.sql,
        guarded = json_guarded(&text.sql, false, JsonCheck::Snowflake(None), site.log),
        unstarted = unstarted(&text.sql),
        raise = raised(&format!(
            "{JSON_FIDELITY}: text DuckDB does not read as JSON, of which Databricks may read a leading value"
        )),
    );
    let value = walked(start, field(extract, "expression"))?;
    Ok(typed(
        format!(
            "list_transform([{value}], lambda {v}: CASE WHEN {v} IS NULL OR json_type({v}) = 'NULL' THEN CAST(NULL AS VARCHAR) \
             WHEN json_type({v}) = 'VARCHAR' THEN json_extract_string({v}, '$') ELSE CAST({v} AS VARCHAR) END)[1]",
            v = LAMBDA_JSON,
        ),
        DatabricksType::String,
    ))
}

/// The JSON `start` walked by the `text:path` path `expression`, as [`json_path`] reads its steps.
pub(crate) fn walked(start: String, expression: &Value) -> Result<String, Refusal> {
    let refuse = |reason: &str| refused(JSON_EXTRACT_KIND, reason.to_owned());
    let Some(("j_s_o_n_path", path)) = node_kind(expression) else {
        return Err(refuse("the JSON path is no path"));
    };
    let steps = list(
        understood(path, "j_s_o_n_path", &["expressions"])?,
        "expressions",
    );
    if steps.is_empty() {
        return Err(refuse("the JSON path has no step"));
    }
    let mut value = start;
    for (at, step) in steps.iter().enumerate() {
        let last = at + 1 == steps.len();
        value = match node_kind(step) {
            Some(("j_s_o_n_path_key", key)) => {
                let key = understood(key, "j_s_o_n_path_key", &["this"])?;
                match node_kind(field(key, "this")) {
                    Some(("identifier", name)) => {
                        keyed(&value, &plain_key(&identifier(name)?)?, false)
                    }
                    _ => return Err(refuse("no rule reads this JSON path step")),
                }
            }
            Some(("j_s_o_n_path_subscript", subscript)) => {
                let subscript = understood(subscript, "j_s_o_n_path_subscript", &["this"])?;
                let this = field(subscript, "this");
                let literal = this.get("literal");
                let written = literal
                    .and_then(|literal| literal.get("value"))
                    .and_then(Value::as_str);
                match (
                    literal
                        .and_then(|literal| literal.get("literal_type"))
                        .and_then(Value::as_str),
                    written,
                ) {
                    (Some("string"), Some(key)) => keyed(&value, &plain_key(key)?, true),
                    (Some("number"), Some(index)) => {
                        let index: u32 = index.parse().map_err(|_| {
                            refuse("no rule reads a JSON path index other than a whole number")
                        })?;
                        format!("json_extract({value}, '$[{index}]')")
                    }
                    _ if this.pointer("/var/this").and_then(Value::as_str) == Some("*") && last => {
                        every(&value)
                    }
                    _ => return Err(refuse("no rule reads this JSON path step")),
                }
            }
            _ => return Err(refuse("no rule reads this JSON path step")),
        };
    }
    Ok(value)
}

/// A JSON path field DuckDB's path quotes as written: none holding a quote or backslash.
fn plain_key(key: &str) -> Result<String, Refusal> {
    match key.contains(['"', '\\', '\'']) || key.is_empty() {
        true => Err(refused(
            JSON_EXTRACT_KIND,
            "no rule reads a JSON path field holding a quote or backslash".to_owned(),
        )),
        false => Ok(key.to_owned()),
    }
}

/// The field `key` of the JSON `value`: as written for a bracketed field; for one written plainly, raising where the object holds the field only in another case, which Databricks reads without case.
fn keyed(value: &str, key: &str, bracketed: bool) -> String {
    let v = LAMBDA_JSON;
    let read = format!("json_extract({v}, '$.\"{key}\"')");
    let read = match bracketed {
        true => read,
        false => format!(
            "CASE WHEN json_type({v}) = 'OBJECT' AND len(list_filter(json_keys({v}), lambda k: lower(k) = lower('{key}') AND k <> '{key}')) > 0 \
             THEN {} ELSE {read} END",
            raised(&format!(
                "{JSON_FIDELITY}: the object holds the field `{key}` in another case, which Databricks reads without case"
            ))
        ),
    };
    format!("list_transform([{value}], lambda {v}: {read})[1]")
}

/// `[*]` of the JSON `value` as the last step: an array of two or more values, none an array or null, as itself; NULL for none; any other value raises, as Databricks flattens or unwraps it.
fn every(value: &str) -> String {
    let v = LAMBDA_JSON;
    format!(
        "list_transform([{value}], lambda {v}: CASE WHEN {v} IS NULL THEN CAST(NULL AS JSON) \
         WHEN json_type({v}) = 'ARRAY' AND json_array_length({v}) >= 2 \
         AND NOT list_has_any(json_type({v}, '$[*]'), ['ARRAY', 'NULL']) THEN {v} ELSE {} END)[1]",
        raised(&format!(
            "{JSON_FIDELITY}: [*] of other than an array of two or more values, none an array or null, which Databricks flattens otherwise"
        ))
    )
}
