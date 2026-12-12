//! VARIANT: PARSE_JSON, TRY_PARSE_JSON, IS_VARIANT_NULL, VARIANT_GET, TO_VARIANT_OBJECT and SCHEMA_OF_VARIANT over JSON-held values, and casts to VARIANT.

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
use crate::databricks::conversion::_helpers::functions::jsons::{json_schema, object_schema};
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    node_kind, outside_function, refused_function, string_literal,
};
use crate::databricks::conversion::_helpers::support::typing::{
    Folded, Schema, folded_text, schema,
};
use crate::databricks::conversion::constants::{
    COLUMN_KIND, FUNCTION_KIND, IS_VARIANT_NULL_NAME, LAMBDA_DOCUMENT, LAMBDA_ELEMENT,
    PARSE_JSON_NAME, SCHEMA_OF_VARIANT_NAME, TO_VARIANT_OBJECT_NAME, TRY_PARSE_JSON_NAME,
    TRY_VARIANT_GET_NAME, VARIANT_CAST_ERROR, VARIANT_ESCAPE_ERROR, VARIANT_EXPLODE_NAME,
    VARIANT_EXPLODE_OUTER_NAME, VARIANT_GET_NAME, VARIANT_RULE,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted};
use crate::databricks::text_formats::constants::{
    JSON_RESPELLED_NUMBER, JSON_RUN_ON_NUMBER, JSON_STARTABLE, JSON_UNCLOSED_STRING,
    JSON_WHOLE_WORD, JSON_WORD_START, VARIANT_PLAIN_DECIMAL,
};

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
    Ok(typed(
        format!(
            "CAST({} AS {})",
            bound(&value.sql, d, &body),
            data_type.duckdb_name()
        ),
        data_type,
    ))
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

/// `SCHEMA_OF_VARIANT(variant)`: NULL for NULL, `VOID` for JSON null, and the type of an object of scalars and arrays of one scalar type, a string, a whole number, a boolean or such an array, as Databricks names it. Of PARSE_JSON of a column or literal, whose text the conversion sees, a plain decimal is named `DECIMAL(p,s)`, and text holding a number DuckDB spells otherwise, a fraction ending in zero or an exponent, raises. Any other value raises, as no recording shows how Databricks names it.
fn schema_of_variant(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [argument] = args else {
        return Err(refused_function(
            name,
            format!("no rule converts {name} of other than one value"),
        ));
    };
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
            "(CASE WHEN regexp_matches({text}, '{JSON_RESPELLED_NUMBER}') THEN {} ELSE {schema} END)",
            raised(&format!(
                "{JSON_FIDELITY}: {name} of JSON holding a number DuckDB spells otherwise, whose type no recording shows Databricks naming"
            ))
        ),
        None => schema,
    };
    Ok(typed(sql, DatabricksType::String))
}

/// The SQL of the text `argument` parses when it is PARSE_JSON or TRY_PARSE_JSON of a column or a string literal, which reads the same each time it is named; `None` for any other VARIANT.
fn parsed_text(argument: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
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
