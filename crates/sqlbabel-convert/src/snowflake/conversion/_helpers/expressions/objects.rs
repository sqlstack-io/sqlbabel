//! OBJECT_CONSTRUCT, OBJECT_INSERT and OBJECT_DELETE over VARIANT values held as DuckDB `JSON`.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::string_literal::string_literal;
use sqlbabel_blocks::semi_structured::constants::{JSON_FIDELITY, VARIANT_TYPED_VALUES};
use sqlbabel_blocks::semi_structured::main::json_decimal::json_decimal;
use sqlbabel_blocks::semi_structured::main::json_guarded::json_guarded;
use sqlbabel_blocks::semi_structured::models::JsonCheck;
use sqlbabel_blocks::semi_structured::models::TypedSource;
use sqlbabel_blocks::variants::main::json_object_construct::json_object_construct;
use sqlbabel_blocks::variants::main::json_object_delete::json_object_delete;
use sqlbabel_blocks::variants::main::json_object_insert::json_object_insert;
use sqlbabel_blocks::variants::main::json_typed_text::json_typed_text;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::schemas::models::{Holding, LeafKind};
use sqlbabel_semantics::snowflake::typing::constants::MAX_PRECISION;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::held::{built, leaves};
use crate::snowflake::conversion::_helpers::expressions::scalar::{
    convert_expression, convert_held,
};
use crate::snowflake::conversion::_helpers::queries::query::star;
use crate::snowflake::conversion::_helpers::support::declared::rely_on_declared;
use crate::snowflake::conversion::_helpers::support::divergence::{allows, diverge};
use crate::snowflake::conversion::_helpers::support::scope::{
    Context, Emitted, Literal, VariantRoot,
};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    node_construct, node_kind, payload_object, require_understood,
};
use crate::snowflake::conversion::_helpers::support::typed_leaves::container_kind;
use crate::snowflake::conversion::constants::{
    KEEP_NULL_CONSTRUCTOR, MICROSECOND_DIGITS, MILLISECOND_DIGITS, OBJECT_CONSTANT_KIND,
    OBJECT_CONSTRUCT_RULE, OBJECT_CONSTRUCTOR, OBJECT_DELETE_RULE, OBJECT_INSERT_RULE,
    TYPE_SUFFIX_UNREMOVED, VARIANT_TIMESTAMP_MILLIS, WHOLE_JSON_DIGITS,
};
use sqlbabel_policy::policy::constants::SESSION_TIMEZONE_UTC;

/// OBJECT_DELETE of a VARIANT and text keys.
pub(crate) fn object_delete(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(OBJECT_DELETE_RULE);
    let [object, keys @ ..] = arguments else {
        return Err(refused(construct, "OBJECT_DELETE without an object"));
    };
    if keys.is_empty() {
        return Err(refused(construct, "OBJECT_DELETE without a key"));
    }
    let object = variant(object, construct, site)?;
    let keys = keys
        .iter()
        .map(|key| text_key(key, construct, site))
        .collect::<Result<Vec<String>, Refusal>>()?;
    Ok(semi_structured(json_object_delete(
        &object,
        &keys,
        site.context.log,
    )))
}

/// OBJECT_INSERT of a VARIANT, a text key, a value and an optional literal update flag.
pub(crate) fn object_insert(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(OBJECT_INSERT_RULE);
    let (object, key, value, update) = match arguments {
        [object, key, value] => (object, key, value, false),
        [object, key, value, update] => (
            object,
            key,
            value,
            boolean_literal(update, construct, site)?,
        ),
        _ => {
            return Err(refused(
                construct,
                "OBJECT_INSERT takes three or four arguments",
            ));
        }
    };
    let object = convert_held(object, site)?;
    if object.data_type != SnowflakeType::SemiStructured {
        return Err(refused(
            construct,
            &format!("an object argument of type {}", object.data_type),
        ));
    }
    let key = text_key(key, construct, site)?;
    let value = convert_held(value, site)?;
    let (leaves, held) = leaves(vec![object, value], construct, site.context)?;
    let [object, value] = leaves.as_slice() else {
        return Err(refused(
            construct,
            "OBJECT_INSERT of other than an object and a value",
        ));
    };
    Ok(built(
        json_object_insert((object, value), (&key, update), log),
        held,
        VariantRoot::Container,
        site.context,
    ))
}

/// OBJECT_CONSTRUCT or OBJECT_CONSTRUCT_KEEP_NULL of text keys and values.
pub(crate) fn object_construct(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(OBJECT_CONSTRUCT_RULE);
    if let [argument] = arguments
        && let Some(("star", payload)) = node_kind(argument)
    {
        let columns = star(payload, site, false)?;
        let mut keys: Vec<String> = Vec::new();
        let mut values: Vec<Emitted> = Vec::new();
        for (column, value) in columns {
            let column =
                column.ok_or_else(|| refused(construct, "a star column without a name"))?;
            if keys.contains(&column) {
                return Err(refused(
                    construct,
                    &format!("the star reads `{column}` more than once"),
                ));
            }
            if value.suffixed {
                return Err(refused(construct, TYPE_SUFFIX_UNREMOVED));
            }
            keys.push(column);
            values.push(value);
        }
        let keys: Vec<String> = keys.iter().map(|key| string_literal(key, log)).collect();
        return constructed(name, (keys, values, true), construct, site.context);
    }
    if !arguments.len().is_multiple_of(2) {
        return Err(refused(
            construct,
            "OBJECT_CONSTRUCT of other than key-value pairs",
        ));
    }
    let mut keys: Vec<String> = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    let mut values: Vec<Emitted> = Vec::new();
    for pair in arguments.chunks(2) {
        let [key, value] = pair else {
            return Err(refused(
                construct,
                "OBJECT_CONSTRUCT of other than key-value pairs",
            ));
        };
        let key = convert_expression(key, site)?;
        if !matches!(key.data_type, SnowflakeType::Varchar | SnowflakeType::Null) {
            return Err(refused(
                construct,
                "an OBJECT_CONSTRUCT key that is not text",
            ));
        }
        if let Some(Literal::Text(text)) = &key.literal {
            texts.push(text.clone());
        }
        keys.push(key.sql);
        values.push(convert_held(value, site)?);
    }
    let constant = texts.len() == keys.len()
        && texts
            .iter()
            .enumerate()
            .all(|(at, text)| !texts[..at].contains(text));
    constructed(name, (keys, values, constant), construct, site.context)
}

/// The object of `keys` and `values` (keys `constant` when distinct literals), NULLs kept by KEEP_NULL.
fn constructed(
    name: &str,
    (keys, values, constant): (Vec<String>, Vec<Emitted>, bool),
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    let leaf_kind = if !values.is_empty() && values.iter().all(|value| value.held == Holding::Xml) {
        Some(LeafKind::XmlFields)
    } else {
        container_kind(&values)
    };
    let tagged_key = match (&keys[..], &values[..]) {
        ([key], [value]) if constant && name == OBJECT_CONSTRUCTOR => {
            let tag = match value.data_type {
                SnowflakeType::Date => Some("D"),
                SnowflakeType::TimestampNtz { .. } => Some("N"),
                _ => None,
            };
            tag.map(|tag| format!("coalesce('O{tag}' || to_json({key})::VARCHAR || ':' || CAST({} AS VARCHAR), 'J{{}}')", value.sql))
        }
        _ => None,
    };
    let (values, held) = leaves(values, construct, context)?;
    let pairs: Vec<(String, String)> = keys.into_iter().zip(values).collect();
    Ok(Emitted {
        leaf_kind,
        tagged_key,
        ..built(
            json_object_construct(
                &pairs,
                (name == KEEP_NULL_CONSTRUCTOR, constant),
                context.log,
            ),
            held,
            VariantRoot::Container,
            context,
        )
    })
}

/// Snowflake parses `{* ILIKE 'pattern'}` as an ILIKE expression around a star.
pub(super) fn braced_wildcard(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("braced_wildcard");
    let filtered;
    let argument = match node_kind(payload) {
        Some(("star", _)) => payload,
        Some(("i_like", predicate)) if predicate["left"].get("star").is_some() => {
            let Some(Literal::Text(pattern)) =
                convert_expression(&predicate["right"], site)?.literal
            else {
                return Err(refused(&construct, "a nonliteral wildcard pattern"));
            };
            filtered = serde_json::json!({"star": {"ilike": pattern}});
            &filtered
        }
        _ => return Err(refused(&construct, "an unsupported object wildcard")),
    };
    object_construct(
        OBJECT_CONSTRUCTOR,
        std::slice::from_ref(argument),
        &construct,
        site,
    )
}

/// An object constant `{'key': value, ...}`, as OBJECT_CONSTRUCT of its pairs.
pub(crate) fn object_constant(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct(OBJECT_CONSTANT_KIND);
    let payload = payload_object(payload, &construct)?;
    require_understood(
        payload,
        &["keys", "values", "curly_brace_syntax", "with_map_keyword"],
        &construct,
    )?;
    let flag = |name: &str| payload.get(name).and_then(Value::as_bool).unwrap_or(false);
    if !flag("curly_brace_syntax") || flag("with_map_keyword") {
        return Err(refused(&construct, "a MAP constructor"));
    }
    let list = |name: &str| {
        payload
            .get(name)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let (keys, values) = (list("keys"), list("values"));
    if keys.len() != values.len() {
        return Err(refused(&construct, "an object constant of unpaired keys"));
    }
    let arguments: Vec<Value> = keys
        .into_iter()
        .zip(values)
        .flat_map(|(key, value)| [key, value])
        .collect();
    object_construct(OBJECT_CONSTRUCTOR, &arguments, &construct, site)
}

/// A converted value as JSON, as Snowflake stores it in a VARIANT.
pub(crate) fn as_json(
    emitted: Emitted,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<String, Refusal> {
    let declared = emitted.declared;
    let sql = emitted.sql;
    let utc_offset = emitted.utc_offset;
    match emitted.data_type {
        SnowflakeType::SemiStructured => Ok(sql),
        SnowflakeType::Null => Ok("CAST(NULL AS JSON)".to_owned()),
        SnowflakeType::Varchar | SnowflakeType::Boolean => Ok(format!("to_json({sql})")),
        SnowflakeType::Number { precision, scale } if scale > 0 => {
            if precision == scale && precision >= MAX_PRECISION {
                return Err(outside_conditions(
                    construct.clone(),
                    format!(
                        "{} in a VARIANT: DuckDB writes it without the leading zero Snowflake \
                         writes, and has no wider DECIMAL to keep it",
                        emitted.data_type
                    ),
                ));
            }
            diverge(context, JSON_FIDELITY, construct)?;
            context.typed.enter_decimal();
            Ok(json_decimal(&sql, (precision, scale), context.log))
        }
        SnowflakeType::Number { precision, .. } if precision <= WHOLE_JSON_DIGITS => {
            diverge(context, JSON_FIDELITY, construct)?;
            Ok(format!("json(CAST({sql} AS VARCHAR))"))
        }
        SnowflakeType::Number { .. } => {
            diverge(context, JSON_FIDELITY, construct)?;
            Ok(json_guarded(
                &format!("CAST({sql} AS VARCHAR)"),
                false,
                JsonCheck::Snowflake(None),
                context.log,
            ))
        }
        SnowflakeType::TimestampTz { .. } if utc_offset => {
            rely_on_declared(&declared, construct, context)?;
            diverge(context, VARIANT_TYPED_VALUES, construct)?;
            context.typed.enter();
            Ok(json_typed_text(
                &sql,
                TypedSource::TimestampLocal,
                context.log,
            ))
        }
        typed @ (SnowflakeType::Date
        | SnowflakeType::TimestampNtz { .. }
        | SnowflakeType::TimestampLtz { .. }) => {
            diverge(context, VARIANT_TYPED_VALUES, construct)?;
            if let SnowflakeType::TimestampLtz { .. } = typed {
                diverge(context, SESSION_TIMEZONE_UTC, construct)?;
            }
            context.typed.enter();
            let source = match typed {
                SnowflakeType::Date => TypedSource::Date,
                SnowflakeType::TimestampNtz { precision }
                    if precision > MILLISECOND_DIGITS
                        && allows(context, VARIANT_TIMESTAMP_MILLIS, construct) =>
                {
                    TypedSource::Millis
                }
                SnowflakeType::TimestampNtz { precision } if precision > MICROSECOND_DIGITS => {
                    TypedSource::TimestampNanos
                }
                SnowflakeType::TimestampNtz { .. } => TypedSource::Timestamp,
                _ => TypedSource::TimestampLocal,
            };
            Ok(json_typed_text(&sql, source, context.log))
        }
        other => Err(refused(
            construct,
            &format!("a {other} value in a VARIANT, which Snowflake keeps typed"),
        )),
    }
}

pub(crate) fn variant(
    node: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    Ok(variant_value(node, construct, site)?.sql)
}

pub(super) fn variant_value(
    node: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let emitted = convert_expression(node, site)?;
    match emitted.data_type {
        SnowflakeType::SemiStructured => Ok(emitted),
        other => Err(refused(
            construct,
            &format!("an object argument of type {other}"),
        )),
    }
}

/// A VARIANT argument read where its element order cannot matter, and whether that is undefined.
pub(crate) fn free_variant(
    node: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<(String, bool), Refusal> {
    let mark = site.context.order.mark();
    let emitted = convert_expression(node, site.order_free(true))?;
    site.context.order.absorb(mark);
    match emitted.data_type {
        SnowflakeType::SemiStructured => Ok((emitted.sql, emitted.unordered)),
        other => Err(refused(
            construct,
            &format!("an object argument of type {other}"),
        )),
    }
}

pub(super) fn text_key(
    node: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    let key = convert_expression(node, site)?;
    match key.data_type {
        SnowflakeType::Varchar => Ok(key.sql),
        SnowflakeType::Null => Ok(format!("CAST({} AS VARCHAR)", key.sql)),
        _ => Err(refused(construct, "a key other than text")),
    }
}

pub(super) fn boolean_literal(
    node: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<bool, Refusal> {
    let emitted = convert_expression(node, site)?;
    match emitted.sql.to_ascii_uppercase().as_str() {
        "TRUE" => Ok(true),
        "FALSE" => Ok(false),
        _ => Err(refused(
            construct,
            "an update flag other than TRUE or FALSE",
        )),
    }
}

pub(crate) fn semi_structured(sql: String) -> Emitted {
    Emitted::new(sql, SnowflakeType::SemiStructured)
}

pub(crate) fn refused(construct: &Construct, reason: &str) -> Refusal {
    outside_conditions(construct.clone(), reason.to_owned())
}
