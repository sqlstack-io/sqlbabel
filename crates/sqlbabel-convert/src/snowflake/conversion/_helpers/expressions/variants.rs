//! OBJECT_PICK, OBJECT_KEYS, ARRAY_ functions, SPLIT, TO_VARIANT and IS_OBJECT-style checks.

use serde_json::Value;
use sqlbabel_blocks::arrays::main::array_for_reader::array_for_reader;
use sqlbabel_blocks::arrays::main::json_array_written::json_array_written;
use sqlbabel_blocks::blocks::constants::NUMBER_RANGE_MESSAGE;
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_blocks::macros::constants::JSON_EXPONENT_V1;
use sqlbabel_blocks::macros::main::helper_call::helper_call;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::semi_structured::constants::{JSON_FIDELITY, VARIANT_TYPED_VALUES};
use sqlbabel_blocks::semi_structured::main::json_array_to_string::json_array_to_string;
use sqlbabel_blocks::semi_structured::models::PickedKeys;
use sqlbabel_blocks::steps::main::marked::marked;
use sqlbabel_blocks::text::main::json_parse_url::json_parse_url;
use sqlbabel_blocks::times::main::time_text::time_text;
use sqlbabel_blocks::variants::main::json_array_cat::json_array_cat;
use sqlbabel_blocks::variants::main::json_array_compact::json_array_compact;
use sqlbabel_blocks::variants::main::json_array_construct::json_array_construct;
use sqlbabel_blocks::variants::main::json_array_construct_compact::json_array_construct_compact;
use sqlbabel_blocks::variants::main::json_array_contains::json_array_contains;
use sqlbabel_blocks::variants::main::json_array_except::json_array_except;
use sqlbabel_blocks::variants::main::json_array_position::json_array_position;
use sqlbabel_blocks::variants::main::json_array_size::json_array_size;
use sqlbabel_blocks::variants::main::json_is_kind::json_is_kind;
use sqlbabel_blocks::variants::main::json_is_typed::json_is_typed;
use sqlbabel_blocks::variants::main::json_object_keys::json_object_keys;
use sqlbabel_blocks::variants::main::json_object_pick::json_object_pick;
use sqlbabel_blocks::variants::main::json_split::json_split;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::failures::constants::NUMBER_OUT_OF_RANGE;
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::schemas::models::LeafKind;
use sqlbabel_semantics::snowflake::typing::constants::MAX_PRECISION;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::arrays::array_function;
use crate::snowflake::conversion::_helpers::expressions::casts::number_literal_text;
use crate::snowflake::conversion::_helpers::expressions::held::{built, leaves, read_json};
use crate::snowflake::conversion::_helpers::expressions::objects::{
    free_variant, refused, semi_structured, text_key, variant,
};
use crate::snowflake::conversion::_helpers::expressions::ordered_aggregates::{
    sorted_array_agg, unordered_array_agg_call,
};
use crate::snowflake::conversion::_helpers::expressions::scalar::{
    call_name, convert_expression, convert_held,
};
use crate::snowflake::conversion::_helpers::expressions::strings::text_operand;
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::builtin;
use crate::snowflake::conversion::_helpers::expressions::text_functions::integer_operand;
use crate::snowflake::conversion::_helpers::support::divergence::{allows, diverge};
use crate::snowflake::conversion::_helpers::support::scope::{
    Context, Emitted, Literal, VariantRoot,
};
use crate::snowflake::conversion::_helpers::support::site::{Placement, Site};
use crate::snowflake::conversion::_helpers::support::tree::{
    LITERAL_STRING, Payload, function_construct, is_distinct, list, node_kind, require_understood,
    unexpected_fields,
};
use crate::snowflake::conversion::_helpers::support::typed_leaves::{
    built_kind, compared_by_text, comparison_key, container_kind,
};
use crate::snowflake::conversion::constants::DUPLICATE_VARIANTS;
use crate::snowflake::conversion::constants::{
    ARRAY_AGG_RULE, ARRAY_APPEND_RULE, ARRAY_CAT_RULE, ARRAY_COMPACT_RULE,
    ARRAY_CONSTRUCT_COMPACT_RULE, ARRAY_CONSTRUCT_NAME, ARRAY_CONSTRUCT_RULE, ARRAY_CONTAINS_RULE,
    ARRAY_EXCEPT_RULE, ARRAY_POSITION_RULE, ARRAY_POSITION_TYPE, ARRAY_SET_RULE, ARRAY_SIZE_RULE,
    ARRAY_TO_STRING_RULE, AS_VARIANT_RULE, COUNTED_ARRAY_FUNCTIONS, DATE_NAME, FUNCTION_KIND,
    NULL_KIND, OBJECT_CONSTRUCT_RULE, OBJECT_CONSTRUCTOR, OBJECT_KEYS_RULE, OBJECT_PICK_RULE,
    PARSE_IP_RULE, PARSE_URL_RULE, PICKED_ARRAY_FUNCTIONS, SORTED_ARRAY_FUNCTION, SPLIT_RULE,
    STATEMENT_CLOCKS, TO_VARIANT_RULE, TYPED_CHECKS, VARCHAR_NAME, VARIANT_INSPECT,
    VARIANT_KIND_RULE, VARIANT_KINDS, VARIANT_PATH, VARIANT_TO_VARCHAR, VARIANT_TYPE_NAME,
    VARIANT_TYPED_CHECK,
};

/// A singleton object read back with the same plain key also returns SQL NULL when the key was omitted.
fn singleton_column<'a>(value: &'a Value, site: Site<'_>) -> Option<&'a Value> {
    let path = value.get("j_s_o_n_extract")?.as_object()?;
    if !unexpected_fields(path, &["this", "expression", "variant_extract"]).is_empty() {
        return None;
    }
    let [key, column] = builtin(path.get("this")?, OBJECT_CONSTRUCTOR, site)? else {
        return None;
    };
    let text = key.pointer("/literal/value")?.as_str()?;
    (key.pointer("/literal/literal_type")?.as_str()? == LITERAL_STRING
        && !text.is_empty()
        && text.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && path
            .get("expression")?
            .pointer("/literal/value")?
            .as_str()?
            == text
        && column.get("column").is_some())
    .then_some(column)
}

/// Read a scalar directly, before JSON loses the distinction between bytes and hex text.
pub(super) fn wrapped_column<'a>(value: &'a Value, site: Site<'_>) -> Option<&'a Value> {
    if value.get("j_s_o_n_extract").is_some() {
        return singleton_column(value, site);
    }
    if let Some([column]) = builtin(value, "TO_VARIANT", site) {
        return Some(column);
    }
    let (column, target) = super::structured::plain_cast(value)?;
    (super::casts::data_type_name(target).as_deref() == Some("VARIANT")).then_some(column)
}

pub(super) fn typed_leaf(
    value: &Value,
    target: SnowflakeType,
    site: Site<'_>,
) -> Result<Option<Emitted>, Refusal> {
    let Some(column) = wrapped_column(value, site).filter(|node| node.get("column").is_some())
    else {
        return Ok(None);
    };
    let operand = convert_expression(column, site)?;
    let sql = match (operand.data_type, target) {
        (SnowflakeType::Binary, SnowflakeType::Varchar) => format!("hex({})", operand.sql),
        (SnowflakeType::Time { .. }, SnowflakeType::Varchar) => {
            time_text(&operand.sql, site.context.log)
        }
        (SnowflakeType::TimestampTz { .. }, SnowflakeType::Varchar) => {
            let (Some(wall), Some(text)) = (&operand.literal_clock, &operand.clock_text) else {
                return Ok(None);
            };
            let invalid = raised("VARIANT timestamp text requires whole milliseconds");
            let written = super::casts::written_clock("wall", text, false);
            format!(
                "list_transform([{wall}], lambda wall: CASE WHEN epoch_ns(wall) % 1000000 <> 0 THEN CAST({invalid} AS VARCHAR) ELSE {} END)[1]",
                written.sql
            )
        }
        (
            SnowflakeType::Binary
            | SnowflakeType::Time { .. }
            | SnowflakeType::Date
            | SnowflakeType::TimestampNtz { .. }
            | SnowflakeType::TimestampLtz { .. }
            | SnowflakeType::TimestampTz { .. }
            | SnowflakeType::Number { .. },
            to,
        ) if operand.data_type == to => {
            record_wrapper(value, site);
            return Ok(Some(operand));
        }
        _ => return Ok(None),
    };
    record_wrapper(value, site);
    Ok(Some(Emitted::new(sql, target)))
}

fn record_wrapper(value: &Value, site: Site<'_>) {
    let log = site.context.log;
    if value.get("j_s_o_n_extract").is_some() {
        let _path = log.rule(VARIANT_PATH);
        let _object = log.rule(OBJECT_CONSTRUCT_RULE);
    } else {
        let _cast = log.rule(TO_VARIANT_RULE);
        log.typing(sqlbabel_semantics::snowflake::typing::constants::CAST_TARGET);
    }
}

/// Inspect a column or binary point before casting it to JSON would erase its Snowflake type.
pub(crate) fn direct_kind(
    name: &str,
    value: &Value,
    site: Site<'_>,
) -> Result<Option<Emitted>, Refusal> {
    let rule = match name {
        "TO_JSON" | "TO_VARCHAR" => {
            let Some(text) = typed_leaf(value, SnowflakeType::Varchar, site)? else {
                return Ok(None);
            };
            let (rule, sql) = match name {
                "TO_JSON" => (
                    VARIANT_INSPECT,
                    format!("CAST(to_json({}) AS VARCHAR)", text.sql),
                ),
                _ => (VARIANT_TO_VARCHAR, text.sql),
            };
            let _rule = site.context.log.rule(rule);
            return Ok(Some(Emitted::new(sql, SnowflakeType::Varchar)));
        }
        "TYPEOF" => VARIANT_TYPE_NAME,
        "AS_DATE" | "AS_BINARY" | "AS_TIME" | "AS_TIMESTAMP_NTZ" | "AS_TIMESTAMP_LTZ"
        | "AS_TIMESTAMP_TZ" => AS_VARIANT_RULE,
        _ if TYPED_CHECKS.contains(&name) => VARIANT_TYPED_CHECK,
        "IS_CHAR" | "IS_VARCHAR" | "IS_DOUBLE" | "IS_REAL" | "IS_DECIMAL" | "IS_INTEGER"
        | "IS_BOOLEAN" | "IS_OBJECT" | "IS_ARRAY" => VARIANT_KIND_RULE,
        _ => return Ok(None),
    };
    let target = match name {
        "AS_DATE" => Some(SnowflakeType::Date),
        "AS_BINARY" => Some(SnowflakeType::Binary),
        "AS_TIME" => Some(SnowflakeType::Time { precision: 9 }),
        "AS_TIMESTAMP_NTZ" => Some(SnowflakeType::TimestampNtz { precision: 9 }),
        "AS_TIMESTAMP_LTZ" => Some(SnowflakeType::TimestampLtz { precision: 9 }),
        "AS_TIMESTAMP_TZ" => Some(SnowflakeType::TimestampTz { precision: 9 }),
        _ => None,
    };
    let log = site.context.log;
    let construct = function_construct(name);
    if (TYPED_CHECKS.contains(&name)
        || VARIANT_KINDS.iter().any(|(check, _)| *check == name)
        || matches!(name, "IS_INTEGER" | "IS_DECIMAL"))
        && let Some([text]) = builtin(value, "PARSE_JSON", site)
        && text.get("column").is_some()
        && let raw = convert_expression(text, site)?
        && raw.data_type == SnowflakeType::Varchar
    {
        let arguments = std::slice::from_ref(value);
        let mut test = match name {
            "IS_INTEGER" | "IS_DECIMAL" => {
                super::semi_structured::variant_inspect(name, arguments, &construct, site)?
            }
            _ if TYPED_CHECKS.contains(&name) => {
                return parsed_scalar(name, arguments, &construct, site).map(Some);
            }
            _ => variant_function(name, arguments, &construct, site)?,
        };
        test.sql = format!("if({}, false, {})", exponent_number(&raw.sql), test.sql);
        return Ok(Some(test));
    }
    let mismatch = |sql, data_type| Emitted {
        utc_offset: matches!(data_type, SnowflakeType::TimestampTz { .. }),
        ..Emitted::new(sql, data_type)
    };
    if let Some(data_type) = target
        && builtin(value, "PARSE_JSON", site).is_some()
    {
        let _rule = log.rule(rule);
        let json = variant(value, &construct, site)?;
        let kind = name.trim_start_matches("AS_");
        let sql = cast(
            &format!("CASE WHEN json_type({json}) = '{kind}' THEN CAST({json} AS VARCHAR) END"),
            data_type,
            log,
        )
        .map_err(|reason| refused(&construct, &reason))?;
        return Ok(Some(mismatch(sql, data_type)));
    }
    let Some(column) = wrapped_column(value, site) else {
        return Ok(None);
    };
    let clock = column.get("function").is_some_and(|call| {
        let name = call_name(call);
        STATEMENT_CLOCKS
            .iter()
            .any(|id| id.strip_prefix("fn:") == Some(name.as_str()))
            && !site.context.schema.functions.contains_key(&name)
            && !site.context.options.overrides.contains_key(&name)
    });
    if column.get("column").is_none()
        && !(rule == VARIANT_TYPE_NAME
            && (clock
                || ["ST_ASBINARY", "ST_ASWKB", "ST_ASEWKB"]
                    .iter()
                    .any(|reader| builtin(column, reader, site).is_some())))
    {
        return Ok(None);
    }
    let operand = convert_expression(column, site)?;
    let kind = match operand.data_type {
        SnowflakeType::Date => "DATE",
        SnowflakeType::Time { .. } => "TIME",
        SnowflakeType::TimestampNtz { .. } => "TIMESTAMP_NTZ",
        SnowflakeType::TimestampLtz { .. } => "TIMESTAMP_LTZ",
        SnowflakeType::TimestampTz { .. } => "TIMESTAMP_TZ",
        SnowflakeType::Binary => "BINARY",
        SnowflakeType::Float => "DOUBLE",
        SnowflakeType::Number { scale: 0, .. } => "INTEGER",
        SnowflakeType::Number { .. } => "DECIMAL",
        SnowflakeType::Varchar => "VARCHAR",
        SnowflakeType::Boolean => "BOOLEAN",
        _ => return Ok(None),
    };
    let _rule = log.rule(rule);
    record_wrapper(value, site);
    if let Some(data_type) = target {
        if name.strip_prefix("AS_") == Some(kind) {
            return Ok(Some(operand));
        }
        let sql = cast("NULL", data_type, log).map_err(|reason| refused(&construct, &reason))?;
        return Ok(Some(mismatch(sql, data_type)));
    }
    let (result, data_type) = if rule == VARIANT_TYPE_NAME {
        (format!("'{kind}'"), SnowflakeType::Varchar)
    } else {
        let matches = match name {
            "IS_DATE_VALUE" => kind == DATE_NAME,
            "IS_CHAR" => kind == VARCHAR_NAME,
            "IS_DOUBLE" | "IS_REAL" => matches!(kind, "DOUBLE" | "DECIMAL" | "INTEGER"),
            "IS_DECIMAL" => matches!(kind, "DECIMAL" | "INTEGER"),
            _ => name.strip_prefix("IS_") == Some(kind),
        };
        (matches.to_string(), SnowflakeType::Boolean)
    };
    Ok(Some(Emitted::new(
        format!("(CASE WHEN {} IS NOT NULL THEN {result} END)", operand.sql),
        data_type,
    )))
}

/// Keep SQL NULL outside the JSON domain: even the string "undefined" has quotes in JSON.
pub(super) fn scalar_slots(node: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
    let (args, name, rule) = if let Some(args) = builtin(node, ARRAY_CONSTRUCT_NAME, site) {
        (args, ARRAY_CONSTRUCT_NAME, ARRAY_CONSTRUCT_RULE)
    } else if let Some(args) = builtin(node, "ARRAY_CONSTRUCT_COMPACT", site) {
        (
            args,
            "ARRAY_CONSTRUCT_COMPACT",
            ARRAY_CONSTRUCT_COMPACT_RULE,
        )
    } else {
        return Ok(None);
    };
    let json_null = |arg: &Value| {
        name == ARRAY_CONSTRUCT_NAME
            && matches!(builtin(arg, "PARSE_JSON", site), Some([text])
            if text.pointer("/literal/value").and_then(Value::as_str) == Some("null"))
    };
    if args.is_empty()
        || !args.iter().all(|arg| {
            matches!(node_kind(arg), Some(("column" | "literal" | NULL_KIND, _))) || json_null(arg)
        })
    {
        return Ok(None);
    }
    let values = args
        .iter()
        .map(|arg| convert_held(arg, site))
        .collect::<Result<Vec<_>, _>>()?;
    if !values.iter().zip(args).all(|(value, arg)| {
        matches!(
            value.data_type,
            SnowflakeType::Null
                | SnowflakeType::Boolean
                | SnowflakeType::Varchar
                | SnowflakeType::Number { scale: 0, .. }
                | SnowflakeType::Number {
                    precision: 1..=15,
                    ..
                }
        ) || json_null(arg)
    }) {
        return Ok(None);
    }
    let _rule = site.context.log.rule(rule);
    let called = function_construct(name);
    diverge(site.context, JSON_FIDELITY, &called)?;
    let (values, _) = leaves(values, &called, site.context)?;
    let slots = format!("[{}]", values.join(", "));
    let slots = if name == ARRAY_CONSTRUCT_NAME {
        slots
    } else {
        format!("list_filter({slots}, lambda v: v IS NOT NULL)")
    };
    Ok(Some(format!(
        "list_transform({slots}, lambda v: coalesce(CAST(v AS VARCHAR), 'undefined'))"
    )))
}

/// Search a direct constructor before JSON turns undefined slots into nulls and dates into text.
fn array_search(
    (needle, array): (&Value, &Value),
    position: bool,
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    let context = site.context;
    let reads = context.typed.reads();
    let label = matches!(super::casts::literal_cast(needle), Some((text, SnowflakeType::SemiStructured))
        if text.bytes().all(|b| b.is_ascii_alphabetic()) && text.bytes().any(|b| !b.is_ascii_hexdigit()));
    let needle = convert_expression(needle, site)?;
    let sql = match needle.data_type {
        SnowflakeType::SemiStructured => &needle.sql,
        SnowflakeType::Null if position => "CAST(NULL AS JSON)",
        other => return Err(refused(construct, &format!("a needle of type {other}"))),
    };
    if needle.temporal_scalar.is_none()
        && !needle.is_variant_held()
        && let Some(slots) = scalar_slots(array, site)?
    {
        compared_by_text(context.typed.since(reads), construct, context)?;
        let invalid = raised(&format!(
            "{JSON_FIDELITY}: expected a scalar array search value"
        ));
        let key = format!(
            "CASE WHEN json_type(pair[1]) IN ('ARRAY','OBJECT','DOUBLE') THEN {invalid} \
            ELSE coalesce(CAST(pair[1] AS VARCHAR), 'undefined') END"
        );
        let result = if position {
            format!("list_position(pair[2], {key}) - 1")
        } else {
            format!(
                "CASE WHEN list_contains(pair[2], {key}) THEN TRUE WHEN pair[1] IS NOT NULL THEN FALSE END"
            )
        };
        return Ok(format!(
            "list_transform([({sql}, {slots})], lambda pair: {result})[1]"
        ));
    }
    let mark = context.order.mark();
    let direct_array = builtin(array, ARRAY_CONSTRUCT_NAME, site).is_some();
    let array = convert_expression(
        array,
        if position {
            site
        } else {
            site.order_free(true)
        },
    )?;
    if !position {
        context.order.absorb(mark);
    }
    if array.data_type != SnowflakeType::SemiStructured {
        return Err(refused(
            construct,
            &format!("an object argument of type {}", array.data_type),
        ));
    }
    if direct_array
        && needle.temporal_scalar.is_some()
        && let Some(keys) = array.array_keys
        && let Some(key) = comparison_key(&needle, context)
    {
        let index = format!("list_position({keys}, {key})");
        return Ok(if position {
            format!("({index} - 1)")
        } else {
            format!(
                "(CASE WHEN {index} IS NOT NULL THEN TRUE WHEN {key} IS NOT NULL THEN FALSE END)"
            )
        });
    }
    let (untainted, sourced) = context.typed.since(reads);
    compared_by_text((untainted, sourced && !label), construct, context)?;
    Ok(if position {
        json_array_position((sql, &array.sql), context.log)
    } else {
        json_array_contains((sql, &array.sql), context.log)
    })
}

/// ARRAY_CONSTRUCT, or with `compact` ARRAY_CONSTRUCT_COMPACT, of `values`, held when typed.
pub(crate) fn array_construct(
    values: &[Value],
    compact: bool,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(match compact {
        true => ARRAY_CONSTRUCT_COMPACT_RULE,
        false => ARRAY_CONSTRUCT_RULE,
    });
    diverge(site.context, JSON_FIDELITY, construct)?;
    let values = values
        .iter()
        .map(|value| convert_held(value, site))
        .collect::<Result<Vec<Emitted>, Refusal>>()?;
    let leaf_kind = container_kind(&values);
    let array_keys = if compact || values.is_empty() {
        None
    } else {
        values
            .iter()
            .map(|v| {
                let (tag, sql) = match v.data_type {
                    SnowflakeType::Date => ("D", &v.sql),
                    SnowflakeType::TimestampNtz { .. } => ("N", &v.sql),
                    SnowflakeType::TimestampLtz { .. } => ("L", v.temporal_scalar.as_ref()?),
                    SnowflakeType::Varchar => ("S", &v.sql),
                    _ => return None,
                };
                Some(format!("'{tag}' || CAST({sql} AS VARCHAR)"))
            })
            .collect::<Option<Vec<_>>>()
            .map(|keys| format!("[{}]", keys.join(", ")))
    };
    let (values, held) = leaves(values, construct, site.context)?;
    let sql = match compact {
        true => json_array_construct_compact(&values, log),
        false => {
            let nulls =
                !values.is_empty() && allows(site.context, "array_undefined_as_null", construct);
            json_array_construct(&values, nulls, log)
        }
    };
    Ok(Emitted {
        leaf_kind,
        array_keys,
        ..built(sql, held, VariantRoot::Container, site.context)
    })
}

/// ARRAY_SIZE of an unordered ARRAY_AGG `call`: the count of its non-NULL values.
fn array_agg_size(
    call: &Payload,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(ARRAY_SIZE_RULE);
    let _aggregate = log.rule(ARRAY_AGG_RULE);
    let [value] = list(call, "args") else {
        return Err(refused(construct, "ARRAY_AGG takes one value"));
    };
    let value = convert_expression(value, site.placed(Placement::ROW))?;
    if is_distinct(call) && value.is_variant_held() {
        return Err(refused(
            construct,
            &format!("ARRAY_AGG DISTINCT {DUPLICATE_VARIANTS}"),
        ));
    }
    let argument = if is_distinct(call) {
        let key =
            super::windows::partition_key(value, &function_construct("ARRAY_AGG"), site.context)?;
        format!("DISTINCT {}", key.sql)
    } else {
        value.sql
    };
    let data_type = SnowflakeType::Number {
        precision: 9,
        scale: 0,
    };
    let sql = cast(&format!("count({argument})"), data_type, log)
        .map_err(|reason| refused(construct, &reason))?;
    Ok(Emitted::new(sql, data_type))
}

/// Read only the requested VARIANT kind. Numeric tokens observed as numbers need not round-trip through JSON.
fn as_variant(
    name: &str,
    value: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(AS_VARIANT_RULE);
    let (kind, result, data_type) = match name {
        "AS_ARRAY" => ("'ARRAY'", "v", SnowflakeType::SemiStructured),
        "AS_OBJECT" => ("'OBJECT'", "v", SnowflakeType::SemiStructured),
        "AS_BOOLEAN" => ("'BOOLEAN'", "CAST(v AS BOOLEAN)", SnowflakeType::Boolean),
        "AS_INTEGER" => (
            "'BIGINT', 'UBIGINT', 'DOUBLE'",
            "CASE WHEN regexp_full_match(CAST(v AS VARCHAR), '-?[0-9]+([.]0+)?') THEN CAST(CAST(v AS VARCHAR) AS DECIMAL(38,0)) END",
            SnowflakeType::Number {
                precision: 38,
                scale: 0,
            },
        ),
        "AS_CHAR" | "AS_VARCHAR" => (
            "'VARCHAR'",
            "json_extract_string(v, '$')",
            SnowflakeType::Varchar,
        ),
        _ => (
            "'BIGINT', 'UBIGINT', 'DOUBLE'",
            "CAST(v AS DOUBLE)",
            SnowflakeType::Float,
        ),
    };
    if !matches!(data_type, SnowflakeType::SemiStructured)
        && !value
            .pointer("/function/name")
            .and_then(Value::as_str)
            .is_some_and(|name| {
                name.eq_ignore_ascii_case("PARSE_JSON")
                    && !site.context.schema.functions.contains_key("PARSE_JSON")
                    && !site.context.options.overrides.contains_key("PARSE_JSON")
            })
    {
        return Err(refused(
            construct,
            "a scalar AS conversion outside parsed JSON may read typed VARIANT leaves",
        ));
    }
    let sql = variant(value, construct, site)?;
    let checked = format!(
        "list_transform([CAST({sql} AS JSON)], lambda v: CASE WHEN json_type(v) IN ({kind}) THEN {result} END)[1]"
    );
    if matches!(
        data_type,
        SnowflakeType::Float | SnowflakeType::Number { .. }
    ) && let Some(text) = value.pointer("/function/args/0")
        && matches!(node_kind(text), Some(("literal" | "column", _)))
        && let source = convert_expression(text, site)?
        && source.data_type == SnowflakeType::Varchar
    {
        let raw = source.sql;
        let direct = if data_type == SnowflakeType::Float {
            format!("WHEN {} THEN CAST({raw} AS DOUBLE)", exponent_number(&raw))
        } else {
            format!(
                "WHEN regexp_full_match({raw}, '-?(0|[1-9][0-9]{{0,36}})[.]0+') AND len(replace({raw}, '-', '')) <= 39 THEN CAST({raw} AS DECIMAL(38,0))"
            )
        };
        return Ok(Emitted::new(
            format!("(CASE {direct} ELSE {checked} END)"),
            data_type,
        ));
    }
    Ok(Emitted::new(checked, data_type))
}

/// Snowflake stores a normal exponent number as DOUBLE, never as a fixed decimal.
fn exponent_number(raw: &str) -> String {
    helper_call(JSON_EXPONENT_V1, &[raw])
}

/// Inspect the token before JSON storage loses the distinction between fixed and exponent numbers.
fn parsed_scalar(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let invalid = || refused(construct, "expected PARSE_JSON of a text column or literal");
    let [value, rest @ ..] = arguments else {
        return Err(invalid());
    };
    let Some([text]) = builtin(value, "PARSE_JSON", site) else {
        return Err(invalid());
    };
    if !matches!(node_kind(text), Some(("literal" | "column", _))) {
        return Err(invalid());
    }
    let source = convert_expression(text, site)?;
    if source.data_type != SnowflakeType::Varchar {
        return Err(invalid());
    }
    let raw = source.sql;
    let json = variant(value, construct, site)?;
    let exponent = exponent_number(&raw);
    let (rule, data_type, body) = match (name, rest) {
        ("IS_CHAR" | "IS_VARCHAR", []) => (
            VARIANT_KIND_RULE,
            SnowflakeType::Boolean,
            format!("WHEN {exponent} THEN false ELSE json_type({json}) = 'VARCHAR'"),
        ),
        ("IS_DOUBLE" | "IS_REAL", []) => (
            VARIANT_KIND_RULE,
            SnowflakeType::Boolean,
            format!(
                "WHEN {exponent} THEN true ELSE json_type({json}) IN ('BIGINT','UBIGINT','DOUBLE')"
            ),
        ),
        (_, []) if TYPED_CHECKS.contains(&name) => (
            VARIANT_TYPED_CHECK,
            SnowflakeType::Boolean,
            format!("WHEN {exponent} THEN false WHEN {json} IS NOT NULL THEN false"),
        ),
        ("AS_NUMBER" | "AS_DECIMAL", sizes) => {
            let bad_size = || {
                refused(
                    construct,
                    "expected literal precision and scale within NUMBER limits",
                )
            };
            let size = |node| {
                number_literal_text(node)
                    .ok_or_else(bad_size)?
                    .parse::<u8>()
                    .map_err(|_| bad_size())
            };
            let (precision, scale) = match sizes {
                [] => (38, 0),
                [p] => (size(p)?, 0),
                [p, s] => (size(p)?, size(s)?),
                _ => return Err(bad_size()),
            };
            if !(1..=MAX_PRECISION).contains(&precision)
                || scale > precision
                || scale >= MAX_PRECISION
            {
                return Err(bad_size());
            }
            let overflow = raised(&tagged_message(NUMBER_OUT_OF_RANGE, NUMBER_RANGE_MESSAGE));
            let target = format!("DECIMAL({precision},{scale})");
            let body = format!(
                "WHEN {exponent} THEN NULL WHEN CASE WHEN regexp_full_match({raw}, '-?(0|[1-9][0-9]*)([.][0-9]+)?') AND len(replace(replace({raw}, '-', ''), '.', '')) <= 38 THEN true ELSE json_type({json}) IN ('BIGINT','UBIGINT','DOUBLE') END THEN coalesce(try_cast({raw} AS {target}), CAST({overflow} AS {target}))"
            );
            (
                AS_VARIANT_RULE,
                SnowflakeType::Number { precision, scale },
                body,
            )
        }
        _ => return Err(invalid()),
    };
    let _rule = site.context.log.rule(rule);
    Ok(Emitted::new(format!("(CASE {body} END)"), data_type))
}

/// Inspect the stored kind before attempting a conversion: a string of digits is not a number.
fn held_number(value: &Value, construct: &Construct, site: Site<'_>) -> Result<Emitted, Refusal> {
    let read = construct.name.starts_with("AS_");
    let _rule = site.context.log.rule(if read {
        AS_VARIANT_RULE
    } else {
        VARIANT_KIND_RULE
    });
    let operand = convert_held(value, site)?;
    if !operand.is_variant_held() {
        return Err(refused(construct, "expected a held VARIANT or parsed JSON"));
    }
    let json = read_json(&operand, site.context);
    let numeric = "json_type(v) IN ('DOUBLE', 'BIGINT', 'UBIGINT')";
    let (body, data_type) = if read {
        (
            format!("CASE WHEN {numeric} THEN CAST(v AS DOUBLE) END"),
            SnowflakeType::Float,
        )
    } else {
        (numeric.to_owned(), SnowflakeType::Boolean)
    };
    Ok(Emitted::new(
        format!("list_transform([{json}], lambda v: {body})[1]"),
        data_type,
    ))
}

fn parse_ip(
    (text, kind, mode): (&Value, &Value, &[Value]),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(PARSE_IP_RULE);
    let Some(Literal::Text(kind)) = convert_expression(kind, site)?.literal else {
        return Err(refused(construct, "PARSE_IP needs a literal mode"));
    };
    let kind = kind.to_ascii_lowercase();
    if !matches!(kind.as_str(), "inet" | "cidr") {
        return Err(refused(construct, "PARSE_IP requires INET or CIDR"));
    }
    let text = text_key(text, construct, site)?;
    let permissive = match mode {
        [] => false,
        [flag] if node_kind(flag).is_some_and(|(kind, _)| kind == NULL_KIND) => {
            return Ok(semi_structured("CAST(NULL AS JSON)".to_owned()));
        }
        [flag] if number_literal_text(flag).as_deref() == Some("1") => true,
        _ => return Err(refused(construct, "unsupported PARSE_IP mode")),
    };
    diverge(site.context, JSON_FIDELITY, construct)?;
    Ok(semi_structured(super::ip_addresses::parse_ip(
        &text, &kind, permissive,
    )))
}

/// OBJECT_KEYS returns only strings; the types of the values do not enter the set comparison.
fn except_operand(
    node: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<(String, bool), Refusal> {
    let reads = site.context.typed.reads();
    let result = free_variant(node, construct, site)?;
    if builtin(node, "OBJECT_KEYS", site).is_none() {
        compared_by_text(site.context.typed.since(reads), construct, site.context)?;
    }
    Ok(result)
}

/// One of the semi-structured functions this module converts, by its upper-case name.
pub(crate) fn variant_function(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    match (name, arguments) {
        ("AS_DOUBLE" | "AS_REAL" | "IS_DOUBLE" | "IS_REAL", [value])
            if builtin(value, "PARSE_JSON", site).is_none() =>
        {
            held_number(value, construct, site)
        }
        (
            "IS_CHAR" | "IS_VARCHAR" | "IS_REAL" | "IS_DOUBLE" | "IS_DATE_VALUE" | "AS_NUMBER"
            | "AS_DECIMAL",
            _,
        ) => parsed_scalar(name, arguments, construct, site),
        (
            "AS_ARRAY" | "AS_OBJECT" | "AS_BOOLEAN" | "AS_CHAR" | "AS_VARCHAR" | "AS_DOUBLE"
            | "AS_REAL" | "AS_INTEGER",
            [value],
        ) => as_variant(name, value, construct, site),
        ("OBJECT_KEYS", [object]) => {
            let _rule = log.rule(OBJECT_KEYS_RULE);
            let object = variant(object, construct, site)?;
            Ok(semi_structured(json_object_keys(&object, log)))
        }
        ("OBJECT_PICK", [object, keys @ ..]) if !keys.is_empty() => {
            object_pick(object, keys, construct, site)
        }
        ("ARRAY_CONSTRUCT", values) => array_construct(values, false, construct, site),
        ("ARRAY_CONSTRUCT_COMPACT", values) => array_construct(values, true, construct, site),
        ("ARRAY_EXCEPT", [left, right]) => {
            let _rule = log.rule(ARRAY_EXCEPT_RULE);
            diverge(site.context, JSON_FIDELITY, construct)?;
            let (left, left_unordered) = except_operand(left, construct, site)?;
            let (right, right_unordered) = except_operand(right, construct, site)?;
            Ok(Emitted {
                unordered: left_unordered || right_unordered,
                ..semi_structured(json_array_except((&left, &right), log))
            })
        }
        ("ARRAY_POSITION", [needle, array]) => {
            let _rule = log.rule(ARRAY_POSITION_RULE);
            diverge(site.context, JSON_FIDELITY, construct)?;
            let position = array_search((needle, array), true, construct, site)?;
            Ok(Emitted::new(
                cast(&position, ARRAY_POSITION_TYPE, log)
                    .map_err(|reason| refused(construct, &reason))?,
                ARRAY_POSITION_TYPE,
            ))
        }
        ("ARRAY_CAT", [left, right]) => {
            let _rule = log.rule(ARRAY_CAT_RULE);
            let (left, left_unordered) = free_variant(left, construct, site)?;
            let (right, right_unordered) = free_variant(right, construct, site)?;
            Ok(Emitted {
                unordered: left_unordered || right_unordered,
                ..semi_structured(json_array_cat((&left, &right), log))
            })
        }
        ("ARRAY_COMPACT", [array]) => {
            let _rule = log.rule(ARRAY_COMPACT_RULE);
            let array = reader_array(array, "ARRAY_COMPACT", construct, site)?;
            Ok(semi_structured(json_array_compact(&array, log)))
        }
        ("ARRAY_SIZE", [array])
            if site.placement.aggregates && unordered_array_agg_call(array).is_some() =>
        {
            let call = unordered_array_agg_call(array)
                .ok_or_else(|| refused(construct, "ARRAY_SIZE of other than ARRAY_AGG"))?;
            array_agg_size(call, construct, site)
        }
        ("ARRAY_SORT", [array])
            if site.placement.aggregates && unordered_array_agg_call(array).is_some() =>
        {
            let call = unordered_array_agg_call(array)
                .ok_or_else(|| refused(construct, "ARRAY_SORT of other than ARRAY_AGG"))?;
            sorted_array_agg(call, site)
        }
        ("ARRAY_SIZE", [array]) => {
            let _rule = log.rule(ARRAY_SIZE_RULE);
            let mark = site.context.order.mark();
            let size = array_size(array, construct, site.order_free(true))?;
            site.context.order.absorb(mark);
            Ok(Emitted::new(
                size,
                SnowflakeType::Number {
                    precision: 9,
                    scale: 0,
                },
            ))
        }
        ("ARRAY_CONTAINS", [value, array]) => {
            let _rule = log.rule(ARRAY_CONTAINS_RULE);
            diverge(site.context, JSON_FIDELITY, construct)?;
            Ok(Emitted::new(
                array_search((value, array), false, construct, site)?,
                SnowflakeType::Boolean,
            ))
        }
        ("ARRAY_TO_STRING", [array, separator]) => {
            let _rule = log.rule(ARRAY_TO_STRING_RULE);
            diverge(site.context, JSON_FIDELITY, construct)?;
            let separator = text_operand(separator, construct, site)?;
            if let Some(written) = written_array(array, Some(&separator), site) {
                return written;
            }
            let array = variant(array, construct, site)?;
            Ok(Emitted::new(
                json_array_to_string((&array, &separator), log),
                SnowflakeType::Varchar,
            ))
        }
        ("SPLIT", [text, separator]) => {
            let _rule = log.rule(SPLIT_RULE);
            let text = text_operand(text, construct, site)?;
            let separator = text_operand(separator, construct, site)?;
            Ok(semi_structured(json_split((&text, &separator), log)))
        }
        ("PARSE_IP", [text, kind, mode @ ..]) if mode.len() <= 1 => {
            parse_ip((text, kind, mode), construct, site)
        }
        ("PARSE_URL", [text, mode @ ..]) if mode.len() <= 1 => {
            let _rule = log.rule(PARSE_URL_RULE);
            let permissive = match mode {
                [] => false,
                [flag] if node_kind(flag).is_some_and(|(kind, _)| kind == NULL_KIND) => {
                    return Ok(semi_structured("CAST(NULL AS JSON)".to_owned()));
                }
                [flag] if number_literal_text(flag).as_deref() == Some("0") => false,
                [flag] if number_literal_text(flag).as_deref() == Some("1") => true,
                _ => {
                    return Err(refused(
                        construct,
                        "expected a literal PARSE_URL mode 0 or 1",
                    ));
                }
            };
            diverge(site.context, JSON_FIDELITY, construct)?;
            let text = text_operand(text, construct, site)?;
            Ok(semi_structured(json_parse_url(&text, permissive, log)))
        }
        ("TO_VARIANT", [value]) => {
            let _rule = log.rule(TO_VARIANT_RULE);
            to_variant(convert_held(value, site)?, construct, site.context)
        }
        (_, [value]) if TYPED_CHECKS.contains(&name) => {
            let _rule = log.rule(VARIANT_TYPED_CHECK);
            let operand = super::objects::variant_value(value, construct, site)?;
            let string_predicate = match operand.leaf_kind {
                Some(LeafKind::Date) => Some("IS_DATE"),
                Some(LeafKind::Timestamp) => Some("IS_TIMESTAMP_NTZ"),
                Some(LeafKind::TimestampLocal) => Some("IS_TIMESTAMP_LTZ"),
                _ => None,
            };
            let value = operand.sql;
            let sql = match string_predicate {
                Some(test) if test == name => format!("(json_type({value}) = 'VARCHAR')"),
                None if allows(site.context, VARIANT_TYPED_VALUES, construct) => {
                    json_is_typed(&value, log)
                }
                _ => format!("(CASE WHEN {value} IS NULL THEN NULL ELSE false END)"),
            };
            Ok(Emitted::new(sql, SnowflakeType::Boolean))
        }
        (SORTED_ARRAY_FUNCTION, [_]) => array_function(name, arguments, construct, site)
            .unwrap_or_else(|| Err(refused(construct, &format!("{name} of one argument")))),
        (_, [value]) => match VARIANT_KINDS.iter().find(|(function, _)| *function == name) {
            Some((_, kind)) => {
                let _rule = log.rule(VARIANT_KIND_RULE);
                let value = variant(value, construct, site)?;
                Ok(Emitted::new(
                    json_is_kind(&value, kind, log),
                    SnowflakeType::Boolean,
                ))
            }
            None => Err(refused(construct, &format!("{name} of one argument"))),
        },
        _ => Err(refused(
            construct,
            &format!("{name} with {} arguments", arguments.len()),
        )),
    }
}

/// OBJECT_PICK of text keys, or of one array of strings an array builder makes.
fn object_pick(
    object: &Value,
    keys: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(OBJECT_PICK_RULE);
    let object = variant(object, construct, site)?;
    let picked = match keys {
        [array] if built_array(array) => {
            diverge(site.context, JSON_FIDELITY, construct)?;
            PickedKeys::Array(variant(array, construct, site)?)
        }
        [key] if builtin(key, "PARSE_JSON", site).is_some() => {
            diverge(site.context, JSON_FIDELITY, construct)?;
            PickedKeys::Variant(variant(key, construct, site)?)
        }
        _ => PickedKeys::Text(
            keys.iter()
                .map(|key| text_key(key, construct, site))
                .collect::<Result<Vec<String>, Refusal>>()?,
        ),
    };
    Ok(semi_structured(json_object_pick(&object, &picked, log)))
}

/// Whether `node` calls a function recorded giving OBJECT_PICK an ARRAY rather than a VARIANT.
fn built_array(node: &Value) -> bool {
    node_kind(node).is_some_and(|(kind, payload)| {
        kind == FUNCTION_KIND && PICKED_ARRAY_FUNCTIONS.contains(&call_name(payload).as_str())
    })
}

/// TO_VARIANT or `::VARIANT` of a converted value: a FLOAT is held as a DuckDB VARIANT.
pub(crate) fn to_variant(
    value: Emitted,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    if value.is_variant_held() {
        return Ok(value);
    }
    let root = match value.data_type {
        SnowflakeType::Date => VariantRoot::Date,
        SnowflakeType::Number { scale, .. } if scale > 0 => VariantRoot::Decimal,
        SnowflakeType::Float => VariantRoot::Double,
        _ => VariantRoot::Dynamic,
    };
    let leaf_kind = built_kind(std::slice::from_ref(&value));
    let temporal_scalar = match value.data_type {
        SnowflakeType::Date | SnowflakeType::TimestampNtz { .. } => Some(value.sql.clone()),
        SnowflakeType::TimestampLtz { .. } => {
            Some(value.temporal_scalar.clone().unwrap_or_else(|| {
                sqlbabel_blocks::temporal::main::utc_wall_time::utc_wall_time(
                    &value.sql,
                    context.log,
                )
            }))
        }
        _ => None,
    };
    let (values, held) = leaves(vec![value], construct, context)?;
    let sql = values.into_iter().next().unwrap_or_default();
    Ok(Emitted {
        root,
        leaf_kind,
        temporal_scalar,
        ..built(sql, held, root, context)
    })
}

/// A direct ARRAY_CONSTRUCT call `node` written as text, or joined by `separator`; None otherwise.
pub(crate) fn written_array(
    node: &Value,
    separator: Option<&str>,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let call = node.get(FUNCTION_KIND).and_then(Value::as_object)?;
    let name = call
        .get("name")
        .and_then(Value::as_str)?
        .to_ascii_uppercase();
    let shadowed = site.context.schema.functions.contains_key(&name)
        || site.context.options.overrides.contains_key(&name);
    if shadowed || name != ARRAY_CONSTRUCT_NAME {
        return None;
    }
    let called = function_construct(&name);
    let _rule = site.context.log.rule(ARRAY_CONSTRUCT_RULE);
    Some(
        require_understood(call, &["name", "args"], &called)
            .and_then(|()| counted_values(list(call, "args"), &called, site))
            .map(|values| {
                Emitted::new(
                    json_array_written(&values, separator, site.context.log),
                    SnowflakeType::Varchar,
                )
            }),
    )
}

/// Count sparse positions without materialising padding or losing undefined elements.
fn array_size(node: &Value, construct: &Construct, site: Site<'_>) -> Result<String, Refusal> {
    let log = site.context.log;
    if let Some([array]) = builtin(node, "ARRAY_DISTINCT", site)
        && let Some(slots) = scalar_slots(array, site)?
    {
        let _rule = log.rule(ARRAY_SET_RULE);
        diverge(
            site.context,
            JSON_FIDELITY,
            &function_construct("ARRAY_DISTINCT"),
        )?;
        return Ok(format!("CAST(list_unique({slots}) AS DECIMAL(9,0))"));
    }
    if let Some([array, position, value]) = builtin(node, "ARRAY_INSERT", site) {
        let _rule = log.rule(ARRAY_APPEND_RULE);
        let called = function_construct("ARRAY_INSERT");
        let array = counted_array(array, &called, site)?;
        let pos = integer_operand(position, &called, site)?;
        let single = counted_elements(std::slice::from_ref(value), &called, site)?;
        let error = raised(&format!(
            "{JSON_FIDELITY}: expected an array and a valid negative index"
        ));
        return Ok(format!(
            "list_transform([({array}, {pos}, {single})], lambda args: CAST(CASE \
            WHEN args[1] IS NULL OR args[2] IS NULL THEN NULL \
            WHEN json_type(args[1]) <> 'ARRAY' OR args[2] < -CAST(json_array_length(args[1]) AS BIGINT) THEN {error} \
            ELSE greatest(CAST(json_array_length(args[1]) AS BIGINT), args[2]) + json_array_length(args[3]) END AS DECIMAL(9,0)))[1]"
        ));
    }
    if let Some([value, count]) = builtin(node, "ARRAY_REPEAT", site) {
        let _rule = log.rule(ARRAY_APPEND_RULE);
        let called = function_construct("ARRAY_REPEAT");
        let count = integer_operand(count, &called, site)?;
        let single = counted_elements(std::slice::from_ref(value), &called, site)?;
        return Ok(format!(
            "list_transform([({count}, {single})], lambda args: CAST(CASE WHEN args[1] IS NOT NULL \
            THEN greatest(args[1], 0) * json_array_length(args[2]) END AS DECIMAL(9,0)))[1]"
        ));
    }
    let array = counted_array(node, construct, site)?;
    marked("snowflake.array_size", &[&array], log, |operands| {
        json_array_size(&operands[0], log)
    })
    .map_err(|reason| missing(construct.clone(), reason))
}

/// Only a direct constructor can distinguish undefined elements from JSON nulls.
pub(super) fn reader_array(
    node: &Value,
    reader: &str,
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    if let Some(values) = builtin(node, ARRAY_CONSTRUCT_NAME, site) {
        let _rule = site.context.log.rule(ARRAY_CONSTRUCT_RULE);
        let values = counted_values(values, &function_construct(ARRAY_CONSTRUCT_NAME), site)?;
        return Ok(array_for_reader(
            &values,
            matches!(reader, "ARRAY_FLATTEN"),
            site.context.log,
        ));
    }
    if matches!(reader, "ARRAY_MIN" | "ARRAY_MAX") {
        return free_variant(node, construct, site).map(|(array, _)| array);
    }
    variant(node, construct, site)
}

/// Preserve undefined positions as JSON nulls where ARRAY_SIZE counts them or ARRAYS_ZIP writes them as null.
pub(crate) fn counted_array(
    node: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    let Some(call) = node.get(FUNCTION_KIND).and_then(Value::as_object) else {
        return held_variant(node, construct, site);
    };
    let name = call
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_uppercase();
    let shadowed = site.context.schema.functions.contains_key(&name)
        || site.context.options.overrides.contains_key(&name);
    if shadowed || !COUNTED_ARRAY_FUNCTIONS.contains(&name.as_str()) {
        return held_variant(node, construct, site);
    }
    let called = function_construct(&name);
    require_understood(call, &["name", "args"], &called)?;
    let log = site.context.log;
    match (name.as_str(), list(call, "args")) {
        ("ARRAY_CONSTRUCT", values) => {
            let _rule = log.rule(ARRAY_CONSTRUCT_RULE);
            counted_elements(values, &called, site)
        }
        ("ARRAY_APPEND" | "ARRAY_PREPEND", [array, value]) => {
            let _rule = log.rule(ARRAY_APPEND_RULE);
            let array = counted_array(array, construct, site)?;
            let single = counted_elements(std::slice::from_ref(value), &called, site)?;
            Ok(match name.as_str() {
                "ARRAY_PREPEND" => json_array_cat((&single, &array), log),
                _ => json_array_cat((&array, &single), log),
            })
        }
        ("ARRAY_CAT", [left, right]) => {
            let _rule = log.rule(ARRAY_CAT_RULE);
            let left = counted_array(left, construct, site)?;
            let right = counted_array(right, construct, site)?;
            Ok(json_array_cat((&left, &right), log))
        }
        _ => held_variant(node, construct, site),
    }
}

/// The values as a JSON array whose length alone is read; a FLOAT held apart refuses.
fn counted_elements(
    values: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    let values = counted_values(values, construct, site)?;
    Ok(json_array_construct(&values, true, site.context.log))
}

/// Each value as JSON, SQL NULL kept; a FLOAT held apart refuses.
fn counted_values(
    values: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Vec<String>, Refusal> {
    diverge(site.context, JSON_FIDELITY, construct)?;
    let values = values
        .iter()
        .map(|value| convert_held(value, site))
        .collect::<Result<Vec<Emitted>, Refusal>>()?;
    let (values, held) = leaves(values, construct, site.context)?;
    if held {
        return Err(refused(
            construct,
            "an array element of a FLOAT, which DuckDB holds apart from JSON",
        ));
    }
    Ok(values)
}

/// A VARIANT argument read as JSON, also when it is VARIANT-held.
fn held_variant(node: &Value, construct: &Construct, site: Site<'_>) -> Result<String, Refusal> {
    let emitted = convert_held(node, site)?;
    match emitted.data_type {
        SnowflakeType::SemiStructured => Ok(read_json(&emitted, site.context)),
        other => Err(refused(
            construct,
            &format!("an object argument of type {other}"),
        )),
    }
}
