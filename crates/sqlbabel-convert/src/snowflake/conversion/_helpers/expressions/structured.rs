//! Direct reads and explicit VARIANT casts of structured values.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::string_literal::string_literal;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::semi_structured::constants::{ARRAY_KIND, JSON_FIDELITY};
use sqlbabel_blocks::semi_structured::main::json_text::json_text;
use sqlbabel_blocks::variants::main::json_array_construct::json_array_construct;
use sqlbabel_blocks::variants::main::json_object_construct::json_object_construct;
use sqlbabel_diagnostics::failures::constants::{
    NULL_ELEMENT, NUMBER_NOT_RECOGNIZED, STRUCTURED_MISMATCH, UNTYPED_ARGUMENT,
};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::constants::NUMBER_38_0;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::casts::{
    data_type_name, number_literal_text,
};
use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::builtin;
use crate::snowflake::conversion::_helpers::support::scope::{Emitted, Literal};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    LITERAL_STRING, function_construct, integer_literal, node_construct, unexpected_fields,
};
use crate::snowflake::conversion::constants::{ARRAY_CONSTRUCT_NAME, STRUCTURED_READ};

/// Consume a typed constructor before projecting it would lose its element types.
pub(crate) fn constructor(
    node: &Value,
    count: bool,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let array = "ARRAY_CONSTRUCT_STRUCTURED";
    let object = "OBJECT_CONSTRUCT_KEEP_NULL_STRUCTURED";
    let (name, args) = if let Some(args) = builtin(node, array, site) {
        (array, args)
    } else if !count {
        (object, builtin(node, object, site)?)
    } else {
        return None;
    };
    let log = site.context.log;
    let _rule = log.rule(STRUCTURED_READ);
    let construct = function_construct(name);
    let refuse = |why| super::objects::refused(&construct, why);
    Some((|| {
        if args.is_empty() || (name == object && !args.len().is_multiple_of(2)) {
            return Err(refuse("expected elements or complete key-value pairs"));
        }
        let mut keys: Vec<String> = Vec::new();
        let mut values: Vec<Emitted> = Vec::new();
        for (index, arg) in args.iter().enumerate() {
            let value = convert_expression(arg, site)?;
            if name == object && index.is_multiple_of(2) {
                if !matches!(value.literal, Some(Literal::Text(_))) || keys.contains(&value.sql) {
                    return Err(refuse("expected distinct literal field names"));
                }
                keys.push(value.sql);
            } else {
                values.push(value);
            }
        }
        let nulls = values
            .iter()
            .filter(|v| v.data_type == SnowflakeType::Null)
            .count();
        if nulls == values.len() || (name == object && nulls > 0) {
            let error = raised(&tagged_message(
                UNTYPED_ARGUMENT,
                "Cannot infer a type from NULL",
            ));
            return Ok(if count {
                size(&error)
            } else {
                super::objects::semi_structured(format!("CAST({error} AS JSON)"))
            });
        }
        if !values.iter().all(|v| {
            matches!(v.data_type, SnowflakeType::Number { .. })
                || (name == object && v.data_type == SnowflakeType::Varchar)
        }) {
            return Err(refuse(
                "expected numeric elements or numeric and text fields",
            ));
        }
        let (values, _) = super::held::leaves(values, &construct, site.context)?;
        let sql = if name == array {
            json_array_construct(&values, count, log)
        } else {
            let pairs = keys.into_iter().zip(values).collect::<Vec<_>>();
            json_object_construct(&pairs, (true, true), log)
        };
        Ok(if count {
            size(&format!("json_array_length({sql})"))
        } else {
            Emitted::new(sql, SnowflakeType::SemiStructured)
        })
    })())
}

/// The operation that consumes the cast before its element type can be lost.
pub(crate) enum Read<'a> {
    /// ARRAY_SIZE or MAP_SIZE.
    Size(&'a str),
    /// A literal subscript.
    Index(&'a Value),
    /// A direct OBJECT field.
    Field(&'a str),
    /// ARRAY(VARCHAR) cast back to ARRAY and then VARCHAR.
    ArrayText,
}

/// Direct casts from supported built-ins retain the source expression's own policy checks.
pub(crate) fn read(
    node: &Value,
    consumer: Read<'_>,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let node = node.pointer("/paren/this").unwrap_or(node);
    let (mut input, mut target) = plain_cast(node)?;
    if matches!(consumer, Read::ArrayText) {
        if data_type_name(target)? != ARRAY_KIND {
            return None;
        }
        (input, target) = plain_cast(input)?;
    }
    if let Some(items) = builtin(input, ARRAY_CONSTRUCT_NAME, site) {
        let "array" = target.get("data_type")?.as_str()? else {
            return None;
        };
        let Read::Index(index) = consumer else {
            return None;
        };
        let Ok(position) = usize::try_from(integer_literal(index)?) else {
            return None;
        };
        if position >= items.len()
            || leaf(target.get("element_type")?)? != SnowflakeType::Varchar
            || !items.iter().all(|item| {
                item.pointer("/literal/literal_type")
                    .and_then(Value::as_str)
                    == Some(LITERAL_STRING)
            })
        {
            return None;
        }
    } else if !matches!(builtin(input, "PARSE_JSON", site)?, [_]) {
        return None;
    }
    let log = site.context.log;
    let (kind, result) = match target.get("data_type")?.as_str()? {
        "array" => ("ARRAY", array(target.get("element_type")?, consumer, log)?),
        "map" => ("OBJECT", map(target, consumer, log)?),
        "object" => match object(target, consumer, log)? {
            Ok(value) => ("OBJECT", value),
            Err(reason) => return Some(Err(reason)),
        },
        _ => return None,
    };
    let _rule = log.rule(STRUCTURED_READ);
    Some(convert_expression(input, site).map(|source| {
        let sql = format!(
            "list_transform([{}], lambda doc: CASE WHEN doc IS NULL OR json_type(doc) = 'NULL' THEN NULL \
             WHEN json_type(doc) <> '{kind}' THEN {} ELSE {} END)[1]",
            source.sql, mismatch(), result.sql
        );
        Emitted::new(sql, result.data_type)
    }))
}

pub(crate) fn plain_cast(node: &Value) -> Option<(&Value, &Value)> {
    let cast = node.get("cast")?.as_object()?;
    if !unexpected_fields(cast, &["this", "to"]).is_empty() {
        return None;
    }
    Some((cast.get("this")?, cast.get("to")?))
}

fn leaf(target: &Value) -> Option<SnowflakeType> {
    match data_type_name(target)?.as_str() {
        "VARCHAR" => Some(SnowflakeType::Varchar),
        "NUMBER" => Some(NUMBER_38_0),
        _ => None,
    }
}

fn mismatch() -> String {
    raised(&tagged_message(
        STRUCTURED_MISMATCH,
        "Typed object schema mismatch in conversion",
    ))
}

fn unverified() -> String {
    raised(&format!(
        "{JSON_FIDELITY}: unverified structured element spelling"
    ))
}

/// Element conversion happens before lookup, including elements the caller does not read.
fn element(sql: &str, data_type: SnowflakeType, log: &ProvenanceLog) -> String {
    if data_type == SnowflakeType::Varchar {
        return json_text(sql, log);
    }
    format!(
        "list_transform([{sql}], lambda item: CASE WHEN item IS NULL OR json_type(item) = 'NULL' THEN NULL \
         WHEN json_type(item) = 'BOOLEAN' THEN item::BOOLEAN::DECIMAL(38,0) \
         WHEN regexp_full_match(trim(json_extract_string(item, '$')), '[+-]?[0-9]+([.][0-9]+)?([eE][+-]?[0-9]+)?') \
         THEN coalesce(try_cast(json_extract_string(item, '$') AS DECIMAL(38,0)), {}) \
         WHEN json_type(item) IN ('ARRAY','OBJECT') OR regexp_full_match(json_extract_string(item, '$'), '[a-zA-Z]*') THEN {} ELSE {} END)[1]",
        unverified(),
        mismatch(),
        unverified()
    )
}

fn size(sql: &str) -> Emitted {
    Emitted::new(
        format!("CAST({sql} AS DECIMAL(9,0))"),
        SnowflakeType::Number {
            precision: 9,
            scale: 0,
        },
    )
}

fn array(target: &Value, consumer: Read<'_>, log: &ProvenanceLog) -> Option<Emitted> {
    let required = matches!(target.get("data_type")?.as_str()?, "not_null");
    let data_type = leaf(if required {
        target.get("inner")?
    } else {
        target
    })?;
    let mut value = element("elem", data_type, log);
    if required {
        let error = raised(&tagged_message(
            NULL_ELEMENT,
            "NULL result in a non-nullable column",
        ));
        value = format!("coalesce({value}, {error})");
    }
    let values = format!("list_transform(doc::JSON[], lambda elem: {value})");
    match consumer {
        Read::Size("ARRAY_SIZE") => Some(size(&format!("len({values})"))),
        Read::Index(index) => {
            let Ok(position) = i32::try_from(integer_literal(index)?) else {
                return None;
            };
            let position = position.checked_add(1)?;
            Some(Emitted::new(format!("{values}[{position}]"), data_type))
        }
        Read::ArrayText if data_type == SnowflakeType::Varchar => Some(Emitted::new(
            format!(
                "'[' || coalesce(array_to_string(list_transform({values}, lambda s: coalesce(to_json(s)::VARCHAR, 'undefined')), ','), '') || ']'"
            ),
            SnowflakeType::Varchar,
        )),
        _ => None,
    }
}

fn map(target: &Value, consumer: Read<'_>, log: &ProvenanceLog) -> Option<Emitted> {
    let key_type = leaf(target.get("key_type")?)?;
    let data_type = leaf(target.get("value_type")?)?;
    let key = if key_type == NUMBER_38_0 {
        format!(
            "CASE WHEN regexp_full_match(pair['key'], '[+-]?[0-9]{{1,38}}([.]0+)?') THEN pair['key']::DECIMAL(38,0) \
             WHEN regexp_full_match(pair['key'], '[a-zA-Z]+') THEN {} ELSE {} END",
            raised(&tagged_message(
                NUMBER_NOT_RECOGNIZED,
                "Numeric map key is not recognized"
            )),
            unverified()
        )
    } else {
        "pair['key']".to_owned()
    };
    let value = element("pair['value']", data_type, log);
    let pairs = format!(
        "list_transform(map_entries(doc::MAP(VARCHAR, JSON)), lambda pair: struct_pack(k := {key}, v := {value}))"
    );
    let entries = if key_type == NUMBER_38_0 {
        format!(
            "list_transform([{pairs}], lambda entries: CASE WHEN list_unique(list_transform(entries, lambda entry: entry['k'])) < len(entries) THEN {} ELSE map_from_entries(entries) END)[1]",
            unverified()
        )
    } else {
        format!("map_from_entries({pairs})")
    };
    match consumer {
        Read::Size("MAP_SIZE") => Some(size(&format!("cardinality({entries})"))),
        Read::Index(index) => {
            let lookup = if key_type == NUMBER_38_0 {
                let Ok(number) = number_literal_text(index)?.parse::<i64>() else {
                    return None;
                };
                format!("CAST({number} AS DECIMAL(38,0))")
            } else {
                if index.pointer("/literal/literal_type")?.as_str()? != LITERAL_STRING {
                    return None;
                }
                string_literal(index.pointer("/literal/value")?.as_str()?, log)
            };
            Some(Emitted::new(
                format!("map_extract_value({entries}, {lookup})"),
                data_type,
            ))
        }
        _ => None,
    }
}

fn object(
    target: &Value,
    consumer: Read<'_>,
    log: &ProvenanceLog,
) -> Option<Result<Emitted, Refusal>> {
    let Read::Field(key) = consumer else {
        return None;
    };
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let mut names: Vec<String> = Vec::new();
    let mut values: Vec<String> = Vec::new();
    let mut selected = None;
    for field in target.get("fields")?.as_array()? {
        let [name, target, required] = field.as_array()?.as_slice() else {
            return None;
        };
        let name = name.as_str()?;
        if required.as_bool()? || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return None;
        }
        let ty = leaf(target)?;
        let quoted = string_literal(name, log);
        if names.contains(&quoted) {
            return None;
        }
        names.push(quoted);
        let value = element(&format!("json_extract(doc, '$.{name}')"), ty, log);
        values.push(format!("({value})::VARCHAR"));
        if name == key {
            selected = Some((values.len(), ty));
        }
    }
    let Some((index, ty)) = selected else {
        return Some(Err(missing(
            node_construct("j_s_o_n_extract"),
            format!(
                "the structured OBJECT does not declare field {key}; Snowflake rejects this read before execution"
            ),
        )));
    };
    let names = names.join(", ");
    let values = values.join(", ");
    let result = format!(
        "CASE WHEN list_sort(json_keys(doc)) <> list_sort([{names}]) THEN {} ELSE [{values}][{index}] END",
        mismatch()
    );
    let sql = if ty == NUMBER_38_0 {
        format!("CAST({result} AS DECIMAL(38,0))")
    } else {
        result
    };
    Some(Ok(Emitted::new(sql, ty)))
}
