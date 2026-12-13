//! VARIANT: PARSE_JSON, TRY_PARSE_JSON, IS_VARIANT_NULL, VARIANT_GET, TO_VARIANT_OBJECT and SCHEMA_OF_VARIANT over JSON-held values, and casts to VARIANT.

use std::collections::BTreeSet;

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::semi_structured::constants::JSON_FIDELITY;
use sqlbabel_blocks::semi_structured::main::json_guarded::json_guarded;
use sqlbabel_blocks::semi_structured::main::json_output::json_output;
use sqlbabel_blocks::semi_structured::models::JsonCheck;
use sqlbabel_diagnostics::failures::constants::VARIANT_NOT_CAST;
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::{bound, quoted_text, typed};
use crate::databricks::conversion::_helpers::functions::jsons::{
    json_schema, json_written, object_schema, walked,
};
use crate::databricks::conversion::_helpers::functions::structs::double_text;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    node_kind, outside_function, refused_function, string_literal,
};
use crate::databricks::conversion::_helpers::support::typing::{
    Folded, Schema, folded_text, schema,
};
use crate::databricks::conversion::constants::{
    COLUMN_KIND, FUNCTION_KIND, IS_VARIANT_NULL_NAME, JSON_EXTRACT_KIND, LAMBDA_DOCUMENT,
    LAMBDA_ELEMENT, LAMBDA_ENTRIES, LAMBDA_JSON, LAMBDA_MARKED, LAMBDA_TEXT, NULL_KIND,
    PARSE_JSON_NAME, SCHEMA_OF_VARIANT_NAME, TO_VARIANT_OBJECT_NAME, TRY_PARSE_JSON_NAME,
    TRY_VARIANT_GET_NAME, VARIANT_CAST_ERROR, VARIANT_ESCAPE_ERROR, VARIANT_EXPLODE_NAME,
    VARIANT_EXPLODE_OUTER_NAME, VARIANT_GET_NAME, VARIANT_RULE,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted, StructField};
use crate::databricks::text_formats::constants::{
    JSON_DECIMAL_DIGITS, JSON_NUMBER_MARK, JSON_RESPELLED_NUMBER, JSON_RUN_ON_NUMBER,
    JSON_STARTABLE, JSON_STRICT_NUMBER, JSON_TOKEN, JSON_UNCLOSED_STRING, JSON_WHOLE_WORD,
    JSON_WORD_START, VARIANT_BIGINT_DIGITS, VARIANT_PLAIN_DECIMAL,
};

/// The name a cast of a VARIANT reads its value under, as VARIANT_GET reads it.
const CAST_NAME: &str = "CAST";
/// The aggregate naming the schema the VARIANT values of a group merge to.
const SCHEMA_OF_VARIANT_AGG_NAME: &str = "SCHEMA_OF_VARIANT_AGG";
/// The aggregate naming the schema Databricks infers from the JSON text of a group.
const SCHEMA_OF_JSON_AGG_NAME: &str = "SCHEMA_OF_JSON_AGG";
/// The schema aggregates a rule of this module converts.
pub(crate) const SCHEMA_AGGREGATES: &[&str] =
    &[SCHEMA_OF_VARIANT_AGG_NAME, SCHEMA_OF_JSON_AGG_NAME];

/// A conversion of the VARIANT function it is named for, of its arguments.
type Conversion = fn(&str, &[Value], Site<'_>) -> Result<Emitted, Refusal>;

/// The VARIANT function `name` of `args`, `None` when `name` is no VARIANT function.
pub(crate) fn variant_call(
    name: &str,
    args: &[Value],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let typed_call: Option<Conversion> = match name {
        VARIANT_GET_NAME | TRY_VARIANT_GET_NAME => Some(variant_get),
        TO_VARIANT_OBJECT_NAME => Some(to_variant_object),
        SCHEMA_OF_VARIANT_NAME => Some(schema_of_variant),
        SCHEMA_OF_VARIANT_AGG_NAME => Some(schema_of_variant_agg),
        SCHEMA_OF_JSON_AGG_NAME => Some(schema_of_json_agg),
        VARIANT_EXPLODE_NAME | VARIANT_EXPLODE_OUTER_NAME => Some(table_only),
        _ => None,
    };
    if let Some(convert) = typed_call {
        let _rule = site.log.rule(VARIANT_RULE);
        return Some(convert(name, args, site));
    }
    let handled = [PARSE_JSON_NAME, TRY_PARSE_JSON_NAME, IS_VARIANT_NULL_NAME];
    if !handled.contains(&name) {
        return None;
    }
    let _rule = site.log.rule(VARIANT_RULE);
    let values: Result<Vec<Emitted>, Refusal> =
        args.iter().map(|arg| expression(arg, site)).collect();
    Some(values.and_then(|values| match (name, values.as_slice()) {
        (IS_VARIANT_NULL_NAME, [value]) if value.data_type == DatabricksType::Variant => Ok(typed(
            format!("coalesce(json_type({}) = 'NULL', false)", value.sql),
            DatabricksType::Boolean,
        )),
        (PARSE_JSON_NAME | TRY_PARSE_JSON_NAME, [text])
            if matches!(
                text.data_type,
                DatabricksType::String | DatabricksType::Null
            ) =>
        {
            site.log.divergence(JSON_FIDELITY, &format!("fn:{name}"));
            Ok(parsed(&text.sql, name == TRY_PARSE_JSON_NAME, site))
        }
        (_, values) => {
            let types: Vec<String> = values.iter().map(|value| value.data_type.name()).collect();
            Err(outside_function(
                name,
                format!("no rule converts {name} of ({})", types.join(", ")),
            ))
        }
    }))
}

/// `VARIANT_GET(variant, path, type)` or, `trying`, TRY_VARIANT_GET, of a literal path of plain fields and indexes and a literal integer or STRING type: NULL where the path finds nothing or JSON null; an integer read as an integer type, raising for one outside it; a plain decimal, which Databricks holds as a DECIMAL, cast to an integer type by truncating toward zero; a string of a whole number inside an integer type read as that number; a string read as STRING, and an object or array as its JSON text, as TO_JSON writes a VARIANT; a whole number or plain decimal read as a DOUBLE, correctly rounded as Databricks converts the DECIMAL it holds a plain decimal as; a boolean read as BOOLEAN; a whole number or plain decimal read as a DECIMAL, rounded half away from zero to its scale as Databricks rounds it, raising Databricks's invalid-cast error where it overflows the precision or for an object or array, or NULL when trying. A string without digits, an object or an array cast to an integer type raises Databricks's invalid-cast error, or is NULL when trying; any other value raises, as no recording shows how Databricks casts it. An array read as an ARRAY of an integer type, STRING, DOUBLE or BOOLEAN has each element read so, a JSON null element NULL; any other value read as an ARRAY raises, as no recording shows how Databricks casts it. Any value read as VARIANT is the value found, JSON null kept as a VARIANT null.
fn variant_get(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value, path, target] = args else {
        return Err(refused_function(
            name,
            format!("no rule converts {name} of other than a value, a path and a type"),
        ));
    };
    let type_text = match folded_text(target) {
        Folded::Text(text) => text,
        Folded::Rejected => {
            return Err(outside_function(
                name,
                format!(
                    "Databricks reads {name}'s type only from a constant string, never a column or NULL"
                ),
            ));
        }
        Folded::Unjudged => {
            return Err(refused_function(
                name,
                format!(
                    "no rule reads {name}'s type from an expression other than a constant string"
                ),
            ));
        }
    };
    let data_type = match schema(&type_text, false) {
        Schema::Read(data_type) => data_type,
        Schema::Rejected => {
            return Err(outside_function(
                name,
                format!("Databricks reads no type from '{type_text}'"),
            ));
        }
        Schema::Unread(reason) => return Err(refused_function(name, reason)),
    };
    let read_type = match data_type {
        DatabricksType::Array(element) => element.scalar(),
        other => other,
    };
    if !read_type.is_integral()
        && !matches!(
            read_type,
            DatabricksType::String
                | DatabricksType::Double
                | DatabricksType::Boolean
                | DatabricksType::Decimal { .. }
                | DatabricksType::Variant
        )
    {
        return Err(refused_function(
            name,
            format!("no rule reads a VARIANT as {}", data_type.name()),
        ));
    }
    let path = match folded_text(path) {
        Folded::Text(text) => Some(text),
        Folded::Rejected | Folded::Unjudged => None,
    };
    let steps = path.as_deref().and_then(variant_path).ok_or_else(|| {
        refused_function(
            name,
            "no rule reads a path other than a literal of plain fields and indexes".to_owned(),
        )
    })?;
    let text = match data_type {
        DatabricksType::String => parsed_text(value, site)?,
        _ => None,
    };
    let value = expression(value, site)?;
    variant_operand(name, &value)?;
    site.log.divergence(JSON_FIDELITY, &format!("fn:{name}"));
    let d = LAMBDA_DOCUMENT;
    let found = match steps.as_str() {
        "$" => d.to_owned(),
        steps => format!("json_extract({d}, '{steps}')"),
    };
    let body = match data_type {
        DatabricksType::Array(element) => {
            let e = LAMBDA_ELEMENT;
            let kind = format!("json_type({found})");
            format!(
                "CASE WHEN {found} IS NULL OR {kind} = 'NULL' THEN NULL \
                 WHEN {kind} = 'ARRAY' THEN list_transform(json_extract({found}, '$[*]'), lambda {e}: {}) ELSE {} END",
                value_read(name, e, element.scalar(), site.log),
                raised(&format!(
                    "{JSON_FIDELITY}: {name} of a value other than an array, which no recording shows Databricks casting to {}",
                    data_type.name()
                ))
            )
        }
        DatabricksType::Variant => found,
        _ => value_read(name, &found, data_type, site.log),
    };
    let sql = format!(
        "CAST({} AS {})",
        bound(&value.sql, d, &body),
        data_type.duckdb_name()
    );
    let Some(text) = text else {
        return Ok(typed(sql, data_type));
    };
    let marked = LAMBDA_MARKED;
    let found = match steps.as_str() {
        "$" => marked.to_owned(),
        steps => format!("json_extract({marked}, '{steps}')"),
    };
    Ok(typed(
        bound(
            &marked_document(&text, &value.sql, site),
            marked,
            &marked_string(&found, &sql),
        ),
        data_type,
    ))
}

/// `source`, a VARIANT a colon path found, cast to `target` as VARIANT_GET reads the value into an integer type, DOUBLE, BOOLEAN or a DECIMAL, by [`value_read`]; `None` for any other type.
pub(crate) fn variant_read(
    source: &Emitted,
    target: DatabricksType,
    log: &ProvenanceLog,
) -> Option<Emitted> {
    let readable = target.is_integral()
        || matches!(
            target,
            DatabricksType::Double | DatabricksType::Boolean | DatabricksType::Decimal { .. }
        );
    let d = LAMBDA_DOCUMENT;
    readable.then(|| {
        let read = value_read(CAST_NAME, d, target, log);
        typed(
            format!(
                "CAST({} AS {})",
                bound(&source.sql, d, &read),
                target.duckdb_name()
            ),
            target,
        )
    })
}

/// The JSON value `found` read as `data_type`, as [`variant_get`] reads it for `name`, TRY_VARIANT_GET reading NULL where VARIANT_GET raises the invalid-cast error: NULL for nothing or JSON null.
fn value_read(name: &str, found: &str, data_type: DatabricksType, log: &ProvenanceLog) -> String {
    let trying = name == TRY_VARIANT_GET_NAME;
    let decimal = matches!(data_type, DatabricksType::Decimal { .. });
    let text = format!("json_extract_string({found}, '$')");
    let kind = format!("json_type({found})");
    let unread = match trying {
        true => "NULL".to_owned(),
        false => raised(&tagged_message(VARIANT_NOT_CAST, VARIANT_CAST_ERROR)),
    };
    let unsure = |what: &str| {
        raised(&format!(
            "{JSON_FIDELITY}: {name} of {what}, which no recording shows Databricks casting to {}",
            data_type.name()
        ))
    };
    let target = data_type.duckdb_name();
    let read = match data_type {
        DatabricksType::String => format!(
            "CASE WHEN {kind} = 'VARCHAR' THEN {text} \
             WHEN {kind} IN ('BIGINT', 'UBIGINT') THEN {text} \
             WHEN {kind} IN ('OBJECT', 'ARRAY') THEN {} ELSE {} END",
            variant_text(found, log),
            unsure("a value other than a string, a whole number, an object or an array")
        ),
        DatabricksType::Double => format!(
            "CASE WHEN {kind} IN ('BIGINT', 'UBIGINT') \
             OR ({kind} = 'DOUBLE' AND regexp_full_match({text}, '{VARIANT_PLAIN_DECIMAL}')) THEN CAST({text} AS DOUBLE) ELSE {} END",
            unsure("a value other than a whole number or a plain decimal")
        ),
        DatabricksType::Boolean => format!(
            "CASE WHEN {kind} = 'BOOLEAN' THEN CAST({text} AS BOOLEAN) ELSE {} END",
            unsure("a value other than a boolean")
        ),
        _ if decimal => format!(
            "CASE WHEN {kind} IN ('OBJECT', 'ARRAY') THEN {unread} \
             WHEN NOT ({kind} IN ('BIGINT', 'UBIGINT') \
             OR ({kind} = 'DOUBLE' AND regexp_full_match({text}, '{VARIANT_PLAIN_DECIMAL}'))) THEN {} \
             WHEN TRY_CAST({text} AS {target}) IS NOT NULL THEN TRY_CAST({text} AS {target}) ELSE {unread} END",
            unsure("a value other than a whole number or a plain decimal")
        ),
        _ => format!(
            "CASE WHEN {kind} IN ('BIGINT', 'UBIGINT') AND TRY_CAST({text} AS {target}) IS NOT NULL THEN TRY_CAST({text} AS {target}) \
             WHEN {kind} = 'DOUBLE' AND regexp_full_match({text}, '{VARIANT_PLAIN_DECIMAL}') \
             AND TRY_CAST(trunc(CAST({text} AS DECIMAL(15,5))) AS {target}) IS NOT NULL THEN TRY_CAST(trunc(CAST({text} AS DECIMAL(15,5))) AS {target}) \
             WHEN {kind} IN ('BIGINT', 'UBIGINT') THEN {} \
             WHEN {kind} = 'VARCHAR' AND regexp_full_match({text}, '-?[0-9]+') \
             AND TRY_CAST({text} AS {target}) IS NOT NULL THEN TRY_CAST({text} AS {target}) \
             WHEN {kind} = 'VARCHAR' AND regexp_matches({text}, '[0-9]') THEN {} \
             WHEN {kind} IN ('VARCHAR', 'OBJECT', 'ARRAY') THEN {unread} ELSE {} END",
            unsure("a whole number outside the type"),
            unsure("a string holding digits"),
            unsure("a value other than a whole number, a string, an object or an array"),
        ),
    };
    format!("CASE WHEN {found} IS NULL OR {kind} = 'NULL' THEN NULL ELSE {read} END")
}

/// The DuckDB JSON path of a VARIANT path of plain fields and indexes, such as `$.a[0]` or `$['a']`, `None` for any other path.
fn variant_path(path: &str) -> Option<String> {
    let mut rest = path.strip_prefix('$')?;
    let mut steps = String::from("$");
    while !rest.is_empty() {
        let (step, after) = match rest.as_bytes()[0] {
            b'.' => {
                let end = rest[1..]
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .map_or(rest.len(), |end| end + 1);
                let key = &rest[1..end];
                (plain_field(key)?, &rest[end..])
            }
            b'[' => {
                let (inside, after) = rest[1..].split_once(']')?;
                let step = match inside
                    .strip_prefix('\'')
                    .and_then(|key| key.strip_suffix('\''))
                {
                    Some(key) => plain_field(key)?,
                    None if !inside.is_empty() && inside.bytes().all(|b| b.is_ascii_digit()) => {
                        format!("[{}]", inside.parse::<u32>().ok()?)
                    }
                    None => return None,
                };
                (step, after)
            }
            _ => return None,
        };
        steps.push_str(&step);
        rest = after;
    }
    Some(steps)
}

/// A field step of a path, `None` unless the field starts with a letter or underscore and holds only letters, digits and underscores.
fn plain_field(key: &str) -> Option<String> {
    let plain = key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    plain.then(|| format!(".\"{key}\""))
}

/// Refuses `value` as the VARIANT argument of `name` unless it is a VARIANT: Databricks rejects any other type, and no rule types a bare NULL.
fn variant_operand(name: &str, value: &Emitted) -> Result<(), Refusal> {
    match value.data_type {
        DatabricksType::Variant => Ok(()),
        DatabricksType::Null => Err(refused_function(
            name,
            format!("no rule types {name} of a bare NULL"),
        )),
        other => Err(outside_function(
            name,
            format!(
                "Databricks rejects {name} of {}: it reads only VARIANT",
                other.name()
            ),
        )),
    }
}

/// `TO_VARIANT_OBJECT(value)` of an array, a map with STRING keys or a struct, of integers, booleans and strings: the VARIANT of its JSON. A NULL element, value or field raises, as no recording shows how Databricks keeps it; STRING and other scalars are rejected, as Databricks casts none of them to VARIANT here.
fn to_variant_object(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [value] = args else {
        return Err(refused_function(
            name,
            format!("no rule converts {name} of other than one value"),
        ));
    };
    let value = expression(value, site)?;
    let scalar = |element: Element| {
        element.scalar().is_integral() || matches!(element, Element::Boolean | Element::String)
    };
    let x = &value.sql;
    let e = LAMBDA_ELEMENT;
    let null_inside = match value.data_type {
        DatabricksType::Array(element) if scalar(element) => {
            format!("list_contains(list_transform({x}, lambda {e}: {e} IS NULL), true)")
        }
        DatabricksType::Map(Element::String, item) if scalar(item) => {
            format!("list_contains(list_transform(map_values({x}), lambda {e}: {e} IS NULL), true)")
        }
        DatabricksType::Struct(fields)
            if fields.iter().all(|field| {
                Element::of(field.data_type)
                    .is_some_and(|element| element != Element::Null && scalar(element))
            }) =>
        {
            let checks: Vec<String> = fields
                .iter()
                .map(|field| format!("struct_extract({x}, {}) IS NULL", quoted_text(field.name)))
                .collect();
            checks.join(" OR ")
        }
        DatabricksType::Array(_)
        | DatabricksType::Map(..)
        | DatabricksType::Struct(_)
        | DatabricksType::StructArray(_) => {
            return Err(refused_function(
                name,
                format!("no rule converts {name} of {}", value.data_type.name()),
            ));
        }
        DatabricksType::Null => {
            return Err(refused_function(
                name,
                format!("no rule types {name} of a bare NULL"),
            ));
        }
        other => {
            return Err(outside_function(
                name,
                format!(
                    "Databricks rejects {name} of {}: it casts only an array, map or struct to VARIANT",
                    other.name()
                ),
            ));
        }
    };
    site.log.divergence(JSON_FIDELITY, &format!("fn:{name}"));
    Ok(typed(
        format!(
            "(CASE WHEN {x} IS NULL THEN CAST(NULL AS JSON) WHEN {null_inside} THEN {} ELSE CAST(to_json({x}) AS JSON) END)",
            raised(&format!(
                "{JSON_FIDELITY}: {name} of a value holding NULL, which no recording shows Databricks keeping"
            ))
        ),
        DatabricksType::Variant,
    ))
}

/// `SCHEMA_OF_VARIANT(variant)`: NULL for NULL, `VOID` for JSON null, and the type of an object of scalars and arrays of one scalar type, a string, a whole number, a boolean or such an array, as Databricks names it. Of PARSE_JSON of a column or literal, whose text the conversion sees, valid JSON is named from its text, each number as Databricks types its digits and an array as its elements widen, by [`text_schema`]; other text holding a number DuckDB spells otherwise, a fraction ending in zero or an exponent, raises. Any other value raises, as no recording shows how Databricks names it.
fn schema_of_variant(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [argument] = args else {
        return Err(refused_function(
            name,
            format!("no rule converts {name} of other than one value"),
        ));
    };
    if let Some((_, schema)) = variant_object(argument, site)? {
        return Ok(typed(schema, DatabricksType::String));
    }
    let value = expression(argument, site)?;
    variant_operand(name, &value)?;
    site.log.divergence(JSON_FIDELITY, &format!("fn:{name}"));
    let text = parsed_text(argument, site)?;
    let decimals = text.is_some();
    let d = LAMBDA_DOCUMENT;
    let body = format!(
        "CASE WHEN {d} IS NULL THEN NULL WHEN json_type({d}) = 'OBJECT' THEN {} ELSE {} END",
        object_schema(d, "OBJECT", |field| json_schema(field, true, decimals)),
        json_schema(d, true, decimals),
    );
    let schema = bound(&value.sql, d, &body);
    let sql = match text {
        Some(text) => format!(
            "(CASE WHEN {text} IS NOT NULL AND json_valid({text}) AND NOT regexp_matches({text}, '{JSON_NUMBER_MARK}') THEN {} \
             WHEN regexp_matches({text}, '{JSON_RESPELLED_NUMBER}') THEN {} ELSE {schema} END)",
            text_schema(&text, site.log),
            raised(&format!(
                "{JSON_FIDELITY}: {name} of JSON holding a number DuckDB spells otherwise, whose type no recording shows Databricks naming"
            ))
        ),
        None => schema,
    };
    Ok(typed(sql, DatabricksType::String))
}

/// `SCHEMA_OF_VARIANT_AGG(variant)`: the schema each value has, as [`schema_of_variant`] names it, merged over the group: VOID where every value is NULL or JSON null, the one schema the others share, and VARIANT for at most one object, one array and one scalar of distinct schemas, which Databricks merges to nothing narrower. Any other mix, or no rows, raises, as no recording shows how Databricks merges it.
fn schema_of_variant_agg(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    if !site.aggregates {
        return Err(refused_function(
            name,
            format!("no rule converts {name} where an aggregate cannot appear"),
        ));
    }
    let row = schema_of_variant(name, args, site.without_aggregates())?;
    let (es, e) = (LAMBDA_ENTRIES, LAMBDA_ELEMENT);
    let kind = format!(
        "CASE WHEN starts_with({e}, 'OBJECT<') THEN 'O' WHEN starts_with({e}, 'ARRAY<') THEN 'A' ELSE 'S' END"
    );
    Ok(typed(
        format!(
            "list_transform([list_distinct(list_filter(list({}), lambda {e}: {e} <> 'VOID'))], lambda {es}: CASE \
             WHEN len({es}) = 0 THEN 'VOID' WHEN len({es}) = 1 THEN {es}[1] \
             WHEN len(list_distinct(list_transform({es}, lambda {e}: {kind}))) = len({es}) THEN 'VARIANT' ELSE {} END)[1]",
            row.sql,
            raised(&format!(
                "{JSON_FIDELITY}: {name} of values whose schemas Databricks merges by rules no recording shows"
            ))
        ),
        DatabricksType::String,
    ))
}

/// `SCHEMA_OF_JSON_AGG(text)` of STRING: `STRING` where every value is NULL or empty, as Databricks infers nothing, and `STRUCT<_corrupt_record: STRING>` where every other value starts no JSON value, as [`unstarted`] decides, which Databricks keeps as a corrupt record. Text that holds only spaces, text that starts a JSON value, or no rows raises, as no recording shows the schema Databricks infers.
fn schema_of_json_agg(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    if !site.aggregates {
        return Err(refused_function(
            name,
            format!("no rule converts {name} where an aggregate cannot appear"),
        ));
    }
    let [argument] = args else {
        return Err(refused_function(
            name,
            format!("no rule converts {name} of other than one value"),
        ));
    };
    let text = expression(argument, site.without_aggregates())?;
    match text.data_type {
        DatabricksType::String => {}
        DatabricksType::Null => {
            return Err(refused_function(
                name,
                format!("no rule types {name} of a bare NULL"),
            ));
        }
        other => {
            return Err(outside_function(
                name,
                format!(
                    "Databricks rejects {name} of {}: it reads only STRING",
                    other.name()
                ),
            ));
        }
    }
    site.log.divergence(JSON_FIDELITY, &format!("fn:{name}"));
    let (es, e) = (LAMBDA_ENTRIES, LAMBDA_ELEMENT);
    Ok(typed(
        format!(
            "list_transform([list_filter(list({}), lambda {e}: {e} <> '')], lambda {es}: CASE \
             WHEN len({es}) = 0 THEN 'STRING' \
             WHEN list_bool_and(list_transform({es}, lambda {e}: NOT regexp_full_match({e}, '\\s+') AND {})) \
             THEN 'STRUCT<_corrupt_record: STRING>' ELSE {} END)[1]",
            text.sql,
            unstarted(e),
            raised(&format!(
                "{JSON_FIDELITY}: {name} of text holding JSON or only spaces, whose schema no recording shows Databricks inferring"
            ))
        ),
        DatabricksType::String,
    ))
}

/// SCHEMA_OF_VARIANT of the JSON text `text`, read through the JSON guards with each number held as a string of its text behind a mark, so a number is named from the text Databricks reads.
fn text_schema(text: &str, log: &ProvenanceLog) -> String {
    let d = LAMBDA_DOCUMENT;
    let body = format!(
        "CASE WHEN {d} IS NULL THEN NULL WHEN json_type({d}) = 'OBJECT' AND len(json_keys({d})) > 0 THEN {} ELSE {} END",
        object_schema(d, "OBJECT", marked_value_schema),
        marked_value_schema(d),
    );
    bound(
        &json_guarded(&marked(text), false, JsonCheck::Snowflake(None), log),
        d,
        &body,
    )
}

/// The JSON text `text` with each number held as a JSON string of its text behind the character U+0001, so DuckDB reads it as written.
fn marked(text: &str) -> String {
    format!(
        "replace(replace(replace(replace(regexp_replace({text}, '{JSON_TOKEN}', chr(1) || '\\1' || chr(2) || '\\2' || chr(3), 'g'), \
         chr(1) || chr(2), '\"\\u0001'), chr(2) || chr(3), '\"'), chr(1), '\"'), chr(3), '\"')"
    )
}

/// `text:path` cast to STRING when `node` is that path of PARSE_JSON of a column or literal, as [`marked_path`] reads it; `None` for any other node.
pub(crate) fn variant_path_text(node: &Value, site: Site<'_>) -> Result<Option<Emitted>, Refusal> {
    let Some((JSON_EXTRACT_KIND, extract)) = node_kind(node) else {
        return Ok(None);
    };
    let colon = extract
        .get("variant_extract")
        .and_then(|flag| flag.pointer("/boolean/value"))
        == Some(&Value::Bool(true));
    let Some(text) = extract
        .get("this")
        .filter(|_| colon)
        .map(|this| parsed_text(this, site))
        .transpose()?
        .flatten()
    else {
        return Ok(None);
    };
    let Some(path) = extract.get("expression") else {
        return Ok(None);
    };
    let _rule = site.log.rule(VARIANT_RULE);
    site.log
        .divergence(JSON_FIDELITY, &format!("node:{JSON_EXTRACT_KIND}"));
    let variant = expression(&extract["this"], site)?;
    let found = walked(marked_document(&text, &variant.sql, site), path)?;
    let unwritten = raised(&format!(
        "{JSON_FIDELITY}: a VARIANT object or array cast to STRING, whose numbers no recording shows Databricks writing"
    ));
    Ok(Some(typed(
        marked_string(&found, &unwritten),
        DatabricksType::String,
    )))
}

/// The VARIANT `variant`, PARSE_JSON or TRY_PARSE_JSON of the text `text`, with its numbers marked as [`marked`] holds them: NULL for NULL, raising for text holding the mark, and `variant` itself, NULL or raising, for text that is no JSON.
fn marked_document(text: &str, variant: &str, site: Site<'_>) -> String {
    format!(
        "(CASE WHEN {text} IS NULL THEN CAST(NULL AS JSON) \
         WHEN json_valid({text}) AND regexp_matches({text}, '{JSON_NUMBER_MARK}') THEN {} \
         WHEN json_valid({text}) THEN {} ELSE {} END)",
        raised(&format!(
            "{JSON_FIDELITY}: JSON holding the character U+0001, which the conversion marks numbers with"
        )),
        json_guarded(&marked(text), false, JsonCheck::Snowflake(None), site.log),
        variant,
    )
}

/// The marked JSON `found` cast to STRING as Databricks casts a VARIANT: NULL for nothing or JSON null, a string as it is, a boolean as `true` or `false`, a number as [`number_string`] writes it, and an object or an array as `other`.
fn marked_string(found: &str, other: &str) -> String {
    let v = LAMBDA_JSON;
    let text = format!("json_extract_string({v}, '$')");
    format!(
        "list_transform([{found}], lambda {v}: CASE WHEN {v} IS NULL OR json_type({v}) = 'NULL' THEN CAST(NULL AS VARCHAR) \
         WHEN json_type({v}) = 'VARCHAR' AND starts_with({text}, chr(1)) THEN {number} \
         WHEN json_type({v}) IN ('VARCHAR', 'BOOLEAN') THEN {text} ELSE {other} END)[1]",
        number = number_string(&format!("substr({text}, 2)")),
    )
}

/// The JSON number text `number` as Databricks casts a VARIANT holding it to STRING: an exponent as Java writes the DOUBLE, a whole number in BIGINT as that BIGINT, a longer one of up to 38 digits as written, and a decimal without its trailing zeros, its point when none follow, or the sign of a zero. Text strict JSON does not write, or a number of more digits, raises, as no recording shows it.
fn number_string(number: &str) -> String {
    let t = LAMBDA_TEXT;
    let unwritten = raised(&format!(
        "{JSON_FIDELITY}: a VARIANT number no recording shows Databricks casting to STRING"
    ));
    let decimal = bound(
        &format!("rtrim(rtrim({number}, '0'), '.')"),
        t,
        &format!(
            "CASE WHEN length(replace(replace({t}, '-', ''), '.', '')) > {JSON_DECIMAL_DIGITS} THEN {unwritten} \
             WHEN {t} = '-0' THEN '0' ELSE {t} END"
        ),
    );
    format!(
        "CASE WHEN NOT regexp_full_match({number}, '{JSON_STRICT_NUMBER}') THEN {unwritten} \
         WHEN regexp_matches({number}, '[eE]') THEN {} \
         WHEN contains({number}, '.') THEN {decimal} \
         WHEN TRY_CAST({number} AS BIGINT) IS NOT NULL THEN CAST(CAST({number} AS BIGINT) AS VARCHAR) \
         WHEN length(ltrim({number}, '-')) <= {JSON_DECIMAL_DIGITS} THEN {number} ELSE {unwritten} END",
        double_text(&format!("CAST({number} AS DOUBLE)")),
    )
}

/// The type Databricks names the marked JSON `value` by: a number by [`number_type`], STRING, BOOLEAN, VOID for null, `OBJECT<>` for an empty object, `ARRAY<VOID>` for an empty array, or an ARRAY of the type its elements widen to, an array of arrays by every inner element. Any other object or deeper arrays raise, as no recording shows them.
fn marked_value_schema(value: &str) -> String {
    let i = LAMBDA_ELEMENT;
    let elements = format!("json_extract({value}, '$[*]')");
    let inner = format!("list_filter({elements}, lambda {i}: json_type({i}) <> 'NULL')");
    let flattened =
        format!("flatten(list_transform({inner}, lambda {i}: json_extract({i}, '$[*]')))");
    let number = number_type(&format!("substr(json_extract_string({value}, '$'), 2)"));
    let m = LAMBDA_ELEMENT;
    format!(
        "CASE {kind} WHEN 'N' THEN list_transform([{number}], lambda {m}: {named})[1] \
         WHEN 'S' THEN 'STRING' WHEN 'B' THEN 'BOOLEAN' WHEN 'Z' THEN 'VOID' \
         WHEN 'A' THEN CASE WHEN json_array_length({value}) = 0 THEN 'ARRAY<VOID>' \
         WHEN len({inner}) > 0 AND list_bool_and(list_transform({inner}, lambda {i}: json_type({i}) = 'ARRAY')) \
         THEN 'ARRAY<ARRAY<' || {nested} || '>>' ELSE 'ARRAY<' || {flat} || '>' END \
         WHEN 'O' THEN CASE WHEN len(json_keys({value})) = 0 THEN 'OBJECT<>' ELSE {other} END \
         ELSE {other} END",
        kind = marked_kind(value),
        named = number_name(m),
        nested = widened(&flattened),
        flat = widened(&elements),
        other = raised(&format!(
            "{JSON_FIDELITY}: the schema of a value no recording shows Databricks naming"
        )),
    )
}

/// The kind of the marked JSON `value`: `N` a number, `S` a string, `B` a boolean, `Z` null, `A` an array, `O` an object.
fn marked_kind(value: &str) -> String {
    format!(
        "CASE json_type({value}) WHEN 'VARCHAR' THEN CASE WHEN starts_with(json_extract_string({value}, '$'), chr(1)) THEN 'N' ELSE 'S' END \
         WHEN 'BOOLEAN' THEN 'B' WHEN 'NULL' THEN 'Z' WHEN 'ARRAY' THEN 'A' ELSE 'O' END"
    )
}

/// The number of the text `number` as Databricks types it, `{k, w, s}`: an exponent a DOUBLE; a whole number BIGINT when BIGINT holds it, else a DECIMAL of its digits, a DOUBLE past 38; a fraction a DECIMAL of its digits once trailing zeros go, `w` whole digits and `s` the scale. Text strict JSON does not write is `INVALID`.
fn number_type(number: &str) -> String {
    let whole = format!("ltrim(replace(split_part({number}, '.', 1), '-', ''), '0')");
    let fraction = format!("rtrim(split_part({number}, '.', 2), '0')");
    format!(
        "CASE WHEN NOT regexp_full_match({number}, '{JSON_STRICT_NUMBER}') THEN {{'k': 'INVALID', 'w': 0, 's': 0}} \
         WHEN regexp_matches({number}, '[eE]') THEN {{'k': 'DOUBLE', 'w': 0, 's': 0}} \
         WHEN NOT contains({number}, '.') AND TRY_CAST({number} AS BIGINT) IS NOT NULL THEN {{'k': 'BIGINT', 'w': {VARIANT_BIGINT_DIGITS}, 's': 0}} \
         WHEN NOT contains({number}, '.') AND length({whole}) > {JSON_DECIMAL_DIGITS} THEN {{'k': 'DOUBLE', 'w': 0, 's': 0}} \
         ELSE {{'k': 'DECIMAL', 'w': greatest(length(ltrim({whole} || {fraction}, '0')), length({fraction}), 1) - length({fraction}), 's': length({fraction})}} END"
    )
}

/// The name of the number type `number`, as [`number_type`] gives it; a DECIMAL past 38 digits or an `INVALID` number raises, as no recording shows it.
fn number_name(number: &str) -> String {
    let part = |name: &str| format!("struct_extract({number}, '{name}')");
    let (k, w, s) = (part("k"), part("w"), part("s"));
    format!(
        "CASE WHEN {k} IN ('BIGINT', 'DOUBLE') THEN {k} \
         WHEN {k} = 'DECIMAL' AND {w} + {s} <= {JSON_DECIMAL_DIGITS} THEN 'DECIMAL(' || ({w} + {s}) || ',' || {s} || ')' \
         ELSE {} END",
        raised(&format!(
            "{JSON_FIDELITY}: the schema of a number no recording shows Databricks naming"
        ))
    )
}

/// The type the marked JSON `elements` widen to, nulls aside: STRING, BOOLEAN, DOUBLE when a number is one, BIGINT, else a DECIMAL of the most whole digits and the largest scale, and VARIANT for strings beside BIGINT and DECIMAL numbers. Only nulls, an array or object, or any other mix raises, as no recording shows Databricks widening it.
fn widened(elements: &str) -> String {
    let (es, x, e, m) = (
        LAMBDA_ENTRIES,
        LAMBDA_ELEMENT,
        LAMBDA_ELEMENT,
        LAMBDA_ELEMENT,
    );
    let all =
        |condition: &str| format!("list_bool_and(list_transform({es}, lambda {x}: {condition}))");
    let any =
        |condition: &str| format!("list_bool_or(list_transform({es}, lambda {x}: {condition}))");
    let number = number_type(&format!("substr(json_extract_string({e}, '$'), 2)"));
    let c = format!("struct_extract({x}, 'c')");
    let n = |name: &str| format!("struct_extract(struct_extract({x}, 'n'), '{name}')");
    let merged = format!(
        "{{'k': CASE WHEN {} THEN 'BIGINT' ELSE 'DECIMAL' END, 'w': list_max(list_transform({es}, lambda {x}: {})), \
         's': list_max(list_transform({es}, lambda {x}: {}))}}",
        all(&format!("{} = 'BIGINT'", n("k"))),
        n("w"),
        n("s"),
    );
    format!(
        "list_transform([list_filter(list_transform({elements}, lambda {e}: {{'c': {kind}, 'n': CASE WHEN {kind} = 'N' THEN {number} END}}), \
         lambda {x}: {c} <> 'Z')], lambda {es}: CASE \
         WHEN len({es}) = 0 OR {invalid} THEN {unnamed} \
         WHEN {strings} THEN 'STRING' WHEN {booleans} THEN 'BOOLEAN' \
         WHEN {numbers} AND {doubles} THEN 'DOUBLE' \
         WHEN {numbers} THEN list_transform([{merged}], lambda {m}: {named})[1] \
         WHEN {scalars} AND NOT {doubles} THEN 'VARIANT' \
         ELSE {mixed} END)[1]",
        kind = marked_kind(e),
        invalid = any(&format!("{} = 'INVALID'", n("k"))),
        strings = all(&format!("{c} = 'S'")),
        booleans = all(&format!("{c} = 'B'")),
        numbers = all(&format!("{c} = 'N'")),
        doubles = any(&format!("{c} = 'N' AND {} = 'DOUBLE'", n("k"))),
        scalars = all(&format!("{c} IN ('S', 'N')")),
        named = number_name(m),
        unnamed = raised(&format!(
            "{JSON_FIDELITY}: the schema of an array of only nulls or of a number no recording shows Databricks naming"
        )),
        mixed = raised(&format!(
            "{JSON_FIDELITY}: the schema of an array mixing values Databricks widens by rules no recording shows"
        )),
    )
}

/// TO_VARIANT_OBJECT of a struct as Databricks writes and names that VARIANT, by [`object_written`]. `None` for any other argument.
pub(crate) fn variant_object(
    argument: &Value,
    site: Site<'_>,
) -> Result<Option<(String, String)>, Refusal> {
    let Some((FUNCTION_KIND, call)) = node_kind(argument) else {
        return Ok(None);
    };
    let named = call
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|name| name.eq_ignore_ascii_case(TO_VARIANT_OBJECT_NAME));
    let Some([inner]) = call
        .get("args")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .filter(|_| named)
    else {
        return Ok(None);
    };
    let value = expression(inner, site)?;
    let DatabricksType::Struct(fields) = value.data_type else {
        return Ok(None);
    };
    let Some(written) = object_written(&value.sql, fields) else {
        return Ok(None);
    };
    let _rule = site.log.rule(VARIANT_RULE);
    Ok(Some(written))
}

/// The struct `value` of `fields` as a VARIANT object, its JSON text and its schema `OBJECT<name: type, ...>`: the fields in byte order at every depth, a NULL field as null and VOID. A DATE, DOUBLE, integer, BOOLEAN or STRING is written as TO_JSON writes it, an array of integers too, its NULL elements as null; a DECIMAL without its trailing zeros, named as Databricks names that number, and a whole one raises; a struct as its own object. The schema names DATE, DOUBLE, BIGINT, BOOLEAN, STRING and such DECIMALs; an array raises there, as no recording shows its name. `None` for another field type, a field name Databricks quotes in a schema, or two alike but for case.
fn object_written(value: &str, fields: &[StructField]) -> Option<(String, String)> {
    let plain = |name: &str| {
        name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    let lowered: BTreeSet<String> = fields
        .iter()
        .map(|field| field.name.to_ascii_lowercase())
        .collect();
    if fields.is_empty()
        || lowered.len() != fields.len()
        || !fields.iter().all(|field| plain(field.name))
    {
        return None;
    }
    let mut sorted: Vec<&StructField> = fields.iter().collect();
    sorted.sort_by_key(|field| field.name);
    let unnamed = raised(&format!(
        "{JSON_FIDELITY}: the schema of a VARIANT array, which no recording shows Databricks naming"
    ));
    let (mut texts, mut types) = (Vec::new(), Vec::new());
    for field in sorted {
        let member = format!("struct_extract({value}, {})", quoted_text(field.name));
        let (text, schema) = match field.data_type {
            DatabricksType::Struct(inner) => object_written(&member, inner)?,
            DatabricksType::Decimal { scale, .. } if scale > 0 => decimal_written(&member),
            DatabricksType::Array(element) if element.scalar().is_integral() => {
                (json_written(&member, field.data_type, 0)?, unnamed.clone())
            }
            data_type @ (DatabricksType::Date
            | DatabricksType::Double
            | DatabricksType::Boolean
            | DatabricksType::String) => (
                json_written(&member, data_type, 0)?,
                format!("'{}'", data_type.name()),
            ),
            data_type if data_type.is_integral() => {
                (json_written(&member, data_type, 0)?, "'BIGINT'".to_owned())
            }
            _ => return None,
        };
        texts.push(format!("'\"{}\":' || coalesce({text}, 'null')", field.name));
        types.push(format!(
            "'{}: ' || CASE WHEN {member} IS NULL THEN 'VOID' ELSE {schema} END",
            field.name
        ));
    }
    Some((
        format!(
            "(CASE WHEN {value} IS NULL THEN NULL ELSE '{{' || {} || '}}' END)",
            texts.join(" || ',' || ")
        ),
        format!(
            "(CASE WHEN {value} IS NULL THEN NULL ELSE 'OBJECT<' || {} || '>' END)",
            types.join(" || ', ' || ")
        ),
    ))
}

/// The DECIMAL `member` of a positive scale as a VARIANT holds it, its trailing zeros dropped, and the type Databricks names that number by, as [`number_type`] reads its text; a whole number raises, as no recording shows how Databricks holds it.
fn decimal_written(member: &str) -> (String, String) {
    let text = format!("CAST({member} AS VARCHAR)");
    let whole = raised(&format!(
        "{JSON_FIDELITY}: a whole DECIMAL in a VARIANT, which no recording shows Databricks holding"
    ));
    let m = LAMBDA_ELEMENT;
    (
        format!(
            "CASE WHEN rtrim(split_part({text}, '.', 2), '0') = '' THEN {whole} ELSE rtrim({text}, '0') END"
        ),
        format!(
            "CASE WHEN rtrim(split_part({text}, '.', 2), '0') = '' THEN {whole} ELSE list_transform([{}], lambda {m}: {})[1] END",
            number_type(&text),
            number_name(m)
        ),
    )
}

/// The SQL of the text `argument` parses when it is PARSE_JSON or TRY_PARSE_JSON of a column or a string literal, which reads the same each time it is named, or a column holding the text it parsed, as [`text_kept`] keeps it; `None` for any other VARIANT.
fn parsed_text(argument: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
    if node_kind(argument).is_some_and(|(kind, _)| kind == COLUMN_KIND) {
        let column = expression(argument, site)?;
        let held = site
            .scope
            .texts
            .iter()
            .find(|(_, guarded)| *guarded == column.sql)
            .filter(|_| column.data_type == DatabricksType::Variant);
        return Ok(held.map(|(held, _)| format!("CAST({held} AS VARCHAR)")));
    }
    let Some((FUNCTION_KIND, call)) = node_kind(argument) else {
        return Ok(None);
    };
    let parses = call
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|name| {
            name.eq_ignore_ascii_case(PARSE_JSON_NAME)
                || name.eq_ignore_ascii_case(TRY_PARSE_JSON_NAME)
        });
    let text = match call
        .get("args")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
    {
        Some([text]) if parses => text,
        _ => return Ok(None),
    };
    let plain = string_literal(text).is_some()
        || node_kind(text).is_some_and(|(kind, _)| kind == COLUMN_KIND);
    match plain {
        true => Ok(Some(expression(text, site)?.sql)),
        false => Ok(None),
    }
}

/// A fixture value of a VARIANT column held as the JSON text PARSE_JSON reads, as written, for [`parsed_text`] to read back: `CAST(PARSE_JSON('...') AS VARIANT)`, or PARSE_JSON or TRY_PARSE_JSON of a string literal, of text that is valid JSON, as that text cast to JSON; NULL as NULL. DuckDB's `json` spells numbers otherwise, where a cast keeps them as written; a read of the column goes through PARSE_JSON's guards by [`kept_read`]. `None` for any other value.
pub(crate) fn text_kept(cell: &Value) -> Option<String> {
    let value = match node_kind(cell) {
        Some(("cast", cast)) => cast.get("this").unwrap_or(&Value::Null),
        _ => cell,
    };
    if node_kind(value).is_some_and(|(kind, _)| kind == NULL_KIND) {
        return Some("CAST(NULL AS JSON)".to_owned());
    }
    let Some((FUNCTION_KIND, call)) = node_kind(value) else {
        return None;
    };
    let parses = call
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|name| {
            name.eq_ignore_ascii_case(PARSE_JSON_NAME)
                || name.eq_ignore_ascii_case(TRY_PARSE_JSON_NAME)
        });
    let Some([text]) = call
        .get("args")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .filter(|_| parses)
    else {
        return None;
    };
    let text = string_literal(text)?;
    match serde_json::from_str::<Value>(text) {
        Ok(_) => {}
        Err(_) => return None,
    }
    Some(format!("CAST({} AS JSON)", quoted_text(text)))
}

/// The fixture column `column`, held as JSON text by [`text_kept`], read as PARSE_JSON reads that text: through the JSON guards, NULL for NULL.
pub(crate) fn kept_read(column: &str, log: &ProvenanceLog) -> String {
    format!(
        "(CASE WHEN {column} IS NULL THEN CAST(NULL AS JSON) ELSE {} END)",
        json_guarded(
            &format!("CAST({column} AS VARCHAR)"),
            false,
            JsonCheck::Snowflake(None),
            log
        )
    )
}

/// VARIANT_EXPLODE or VARIANT_EXPLODE_OUTER called as a scalar function, which Databricks resolves only as a table function.
fn table_only(name: &str, _args: &[Value], _site: Site<'_>) -> Result<Emitted, Refusal> {
    Err(outside_function(
        name,
        format!("Databricks resolves {name} only as a table function, never in an expression"),
    ))
}

/// A VARIANT as Databricks returns it: JSON with keys in byte order at every depth, raising for a string escape other than a quote, backslash, line feed or tab, which no recording shows Databricks writing.
pub(crate) fn variant_text(variant: &str, log: &ProvenanceLog) -> String {
    let text = format!("CAST({} AS VARCHAR)", json_output(variant, log));
    format!(
        "(CASE WHEN regexp_matches({text}, '\\\\[bfru]|\\x7f') THEN {raise} ELSE {text} END)",
        raise = raised(VARIANT_ESCAPE_ERROR)
    )
}

/// Text parsed as Databricks's PARSE_JSON reads it: text DuckDB reads as JSON through the JSON guards; text that starts with no complete JSON value raises DuckDB's malformed-JSON error, or is NULL when `trying`, as recorded; any other text raises, as Databricks reads the value it starts with.
fn parsed(text: &str, trying: bool, site: Site<'_>) -> Emitted {
    let unread = match trying {
        true => "CAST(NULL AS JSON)".to_owned(),
        false => format!("json({text})"),
    };
    let sql = format!(
        "(CASE WHEN {text} IS NULL THEN CAST(NULL AS JSON) \
         WHEN json_valid({text}) THEN {guarded} \
         WHEN {unstarted} THEN {unread} \
         ELSE {prefix} END)",
        guarded = json_guarded(text, false, JsonCheck::Snowflake(None), site.log),
        unstarted = unstarted(text),
        prefix = raised(&format!(
            "{JSON_FIDELITY}: text DuckDB does not read as JSON, of which Databricks may read a leading value"
        )),
    );
    typed(sql, DatabricksType::Variant)
}

/// Whether `text`, which DuckDB does not read as JSON, starts with no complete JSON value: nothing that can open one, a number or word touching other characters, or a string never closed.
pub(crate) fn unstarted(text: &str) -> String {
    format!(
        "(NOT regexp_matches({text}, '{JSON_STARTABLE}') \
         OR regexp_full_match({text}, '{JSON_RUN_ON_NUMBER}') \
         OR regexp_full_match({text}, '{JSON_UNCLOSED_STRING}') \
         OR (regexp_matches({text}, '{JSON_WORD_START}') AND NOT regexp_matches({text}, '{JSON_WHOLE_WORD}')))"
    )
}

/// `source` as a VARIANT: a VARIANT itself, NULL, or a boolean or integer DuckDB's JSON writes as Databricks does.
pub(crate) fn variant_cast(source: &Emitted) -> Option<Emitted> {
    match source.data_type {
        DatabricksType::Variant => Some(source.clone()),
        DatabricksType::Null => Some(typed(
            "CAST(NULL AS JSON)".to_owned(),
            DatabricksType::Variant,
        )),
        DatabricksType::Boolean
        | DatabricksType::TinyInt
        | DatabricksType::SmallInt
        | DatabricksType::Int
        | DatabricksType::BigInt => Some(typed(
            format!("CAST({} AS JSON)", source.sql),
            DatabricksType::Variant,
        )),
        _ => None,
    }
}
