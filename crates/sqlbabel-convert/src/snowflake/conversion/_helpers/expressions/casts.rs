//! CAST, `::` and TRY_CAST.

use crate::snowflake::conversion::_helpers::support::steps::varchar_of_variant;
use serde_json::Value;
use sqlbabel_blocks::blocks::main::boolean_to_number::boolean_to_number;
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_blocks::blocks::main::number_to_boolean::number_to_boolean;
use sqlbabel_blocks::blocks::main::string_literal::string_literal;
use sqlbabel_blocks::blocks::main::text_to_boolean::text_to_boolean;
use sqlbabel_blocks::blocks::main::text_to_float::text_to_float;
use sqlbabel_blocks::blocks::main::text_to_number::text_to_number;
use sqlbabel_blocks::blocks::main::varchar_length_check::varchar_length_check;
use sqlbabel_blocks::blocks::main::varchar_length_try::varchar_length_try;
use sqlbabel_blocks::blocks::models::NumberText;
use sqlbabel_blocks::floats::constants::FLOAT_DECIMAL_DIGITS;
use sqlbabel_blocks::floats::main::float_literal::float_literal;
use sqlbabel_blocks::floats::main::float_to_decimal::float_to_decimal;
use sqlbabel_blocks::floats::main::float_to_text::float_to_text;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::semi_structured::constants::JSON_FIDELITY;
use sqlbabel_blocks::steps::constants::OFFSET_TEXT_ID;
use sqlbabel_blocks::steps::constants::{
    AUTO_INSTANT_ID, AUTO_STAMP_ID, AUTO_UTC_STAMP_ID, TRY_AUTO_INSTANT_ID, TRY_AUTO_STAMP_ID,
    TRY_AUTO_UTC_STAMP_ID,
};
use sqlbabel_blocks::steps::main::marked::marked;
use sqlbabel_blocks::steps::main::marked_as::marked_as;
use sqlbabel_blocks::temporal::main::epoch_to_timestamp::epoch_to_timestamp;
use sqlbabel_blocks::temporal::main::utc_to_zone::utc_to_zone;
use sqlbabel_blocks::temporal::main::utc_wall_time::utc_wall_time;
use sqlbabel_blocks::times::main::text_to_time::text_to_time;
use sqlbabel_blocks::times::main::time_text::time_text;
use sqlbabel_blocks::times::main::timestamp_time::timestamp_time;
use sqlbabel_blocks::times::main::truncate_time::truncate_time;
use sqlbabel_blocks::times::main::written_clock_text::written_clock_text;
use sqlbabel_blocks::times::models::TimeFormat;
use sqlbabel_blocks::variants::main::json_kind_cast::json_kind_cast;
use sqlbabel_blocks::zones::main::utc_zoned::utc_zoned;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::failures::constants::INVALID_TRY_CAST;
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::provenance::models::{ProvenanceLog, RuleScope};
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::types::main::zoned_in_utc::zoned_in_utc;
use sqlbabel_semantics::snowflake::typing::constants::CAST_TARGET;
use sqlbabel_semantics::snowflake::typing::constants::MAX_PRECISION;
use sqlbabel_semantics::snowflake::typing::constants::STRUCTURED_UNSUPPORTED;
use sqlbabel_semantics::snowflake::typing::main::cast_target::cast_target;
use sqlbabel_semantics::snowflake::typing::models::{CastTarget, SnowflakeType};
use sqlbabel_syntax::DataType;

use crate::snowflake::conversion::_helpers::expressions::ip_addresses::ip_text;
use crate::snowflake::conversion::_helpers::expressions::operators::is_iso_date;
use crate::snowflake::conversion::_helpers::expressions::scalar::{
    convert_expression, convert_held,
};
use crate::snowflake::conversion::_helpers::expressions::semi_structured::{
    held_cast, rendered_json, variant_cast, variant_null,
};
use crate::snowflake::conversion::_helpers::expressions::temporal::{
    is_temporal, literal_date, proven_time_text, temporal_cast, time_submicro, timestamp_literal,
    zoned_literal_clock,
};
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::{
    builtin, variant_clock,
};
use crate::snowflake::conversion::_helpers::expressions::variants::{to_variant, written_array};
use crate::snowflake::conversion::_helpers::support::declared::rely_on_declared;
use crate::snowflake::conversion::_helpers::support::divergence::diverge;
use crate::snowflake::conversion::_helpers::support::failure::text_failure;
use crate::snowflake::conversion::_helpers::support::scope::{
    Context, Emitted, Literal, ProjectedClock, VariantRoot,
};
use crate::snowflake::conversion::_helpers::support::shapes::type_family;
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    LITERAL_NUMBER, LITERAL_STRING, field, identifier_name, node_construct, node_kind,
    payload_object, require_understood,
};
use crate::snowflake::conversion::constants::{
    CAST_BOOLEAN, CAST_NUMERIC, CAST_PARSED_TEXT, CAST_SAME_TYPE, CAST_TEMPORAL, CAST_TEXT_LITERAL,
    CAST_TEXT_TIME, CAST_TEXT_TIMESTAMP, CAST_TO_TEXT, CAST_UTC_ZONED, CAST_UUID,
    CURRENCY_NUMBER_MASK, FLOAT_SCALE_FACET, FLOAT_TO_DOUBLE, GROUPED_NUMBER, GROUPED_NUMBER_MASK,
    KEEP_NULL_CONSTRUCTOR, KIND_CAST_TARGETS, MICROSECOND_DIGITS, OBJECT_CONSTRUCTOR,
    OBJECT_TYPE_NAME, TARGET_FACET, TEXT_TYPE_PAIR, TEXT_TYPE_SPELLINGS, TIME_CAST,
    TIMESTAMP_TIME_RULE, TO_BOOLEAN_RULE, TO_DOUBLE_PAIR, TO_NUMBER_PAIR, TO_VARCHAR_PAIR,
    TO_VARIANT_RULE, VARIANT_CAST, VARIANT_KIND_CAST, VARIANT_NAME, VARIANT_TEXT_FUNCTION,
    VARIANT_TO_VARCHAR,
};
use crate::snowflake::text_formats::constants::NTZ_OUTPUT_PATTERN;
use sqlbabel_policy::policy::constants::{
    DATE_TEXT_SPELLING, SESSION_TIMEZONE_UTC, TIMESTAMP_RANGE, TIMESTAMP_TEXT_ROUNDING,
    TIMESTAMP_TZ_OFFSET, TIMESTAMP_TZ_SUBMICRO,
};

/// Serialised kinds of Snowflake's structured types.
const STRUCTURED_KINDS: &[&str] = &["array", "object", "map"];
/// Text Snowflake and DuckDB both read as `true`.
const TRUE_TEXT: &str = "true";
/// Text Snowflake and DuckDB both read as `false`.
const FALSE_TEXT: &str = "false";

/// A cast to a Snowflake type, or a refusal when the conversion's semantics are unproven.
pub(crate) fn convert_cast(
    kind: &str,
    payload: &Value,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let construct = node_construct(kind);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["this", "to"], &construct)?;
    let to = field(payload, "to", &construct)?;
    let type_name = scalar_target(to, &construct, site.context.log)?;
    let log = site.context.log;
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let target = cast_target(&type_name, &ProvenanceLog::default()).map_err(refuse)?;
    log.facet(TARGET_FACET, type_family(target.data_type));
    let operand_node = field(payload, "this", &construct)?;
    if matches!(kind, "cast")
        && type_name == VARIANT_NAME
        && let Some(result) = super::structured::constructor(operand_node, false, site)
    {
        return result;
    }
    if matches!((kind, type_name.as_str()), ("cast", "ARRAY"))
        && let Some(array) = super::numeric_functions::vector_array(operand_node, site)?
    {
        return Ok(array);
    }
    if let Some(digits) = number_literal_text(operand_node)
        && type_name != VARIANT_NAME
        && !is_temporal(target.data_type)
    {
        let _rule = cast_rule(CAST_NUMERIC, log);
        let sql = number_literal_cast(&digits, target.data_type, log).map_err(refuse)?;
        return Ok(Emitted {
            not_null: matches!(kind, "cast")
                && matches!(target.data_type, SnowflakeType::Number { .. }),
            ..Emitted::new(bounded(sql, target, log), target.data_type)
        });
    }
    let trying = matches!(construct.name.as_str(), "try_cast");
    if !trying
        && target.max_length.is_none()
        && matches!(
            target.data_type,
            SnowflakeType::Binary
                | SnowflakeType::Varchar
                | SnowflakeType::Time { .. }
                | SnowflakeType::TimestampNtz { .. }
                | SnowflakeType::TimestampLtz { .. }
                | SnowflakeType::TimestampTz { .. }
        )
        && let Some(leaf) = super::variants::typed_leaf(operand_node, target.data_type, site)?
    {
        let _rule = cast_rule(VARIANT_CAST, log);
        return Ok(leaf);
    }
    if target.data_type == SnowflakeType::Binary {
        return binary_cast(
            convert_expression(operand_node, site)?,
            target.max_length,
            trying,
            (&construct, site),
        );
    }
    if !trying
        && matches!(
            target.data_type,
            SnowflakeType::TimestampTz { precision: 9 }
        )
        && let Some(clock) = variant_clock(operand_node, site)
    {
        let _rule = cast_rule(TO_VARIANT_RULE, log);
        return convert_expression(clock, site);
    }
    if !trying
        && target.data_type == SnowflakeType::Varchar
        && target.max_length.is_none()
        && let Some(result) = direct_text(operand_node, site)?
    {
        return Ok(result);
    }
    if target.data_type == SnowflakeType::Varchar
        && !trying
        && let Some(written) = written_array(operand_node, None, site)
    {
        let _rule = cast_rule(VARIANT_CAST, log);
        let written = written?;
        return Ok(match target.max_length {
            Some(max_length) => Emitted::new(
                varchar_length_check(&written.sql, max_length, log),
                SnowflakeType::Varchar,
            ),
            None => written,
        });
    }
    if !trying
        && type_name == VARIANT_NAME
        && let Some(sql) = super::maps::as_variant(operand_node, site)?
    {
        return Ok(sql);
    }
    let operand = convert_held(operand_node, site)?;
    if !trying
        && let Some(result) = temporal_pair(
            (operand_node, &operand),
            target.data_type,
            (site.context, &construct),
        )?
    {
        return Ok(result);
    }
    if operand.is_variant_held() {
        if type_name == OBJECT_TYPE_NAME
            && !built_object(operand_node)
            && !matches!(operand.root, VariantRoot::Element { .. })
        {
            return Err(refuse(
                "a VARIANT built from a FLOAT cast to OBJECT, other than an OBJECT_CONSTRUCT or an \
                 element read from one, which Snowflake may reject as it compiles"
                    .to_owned(),
            ));
        }
        return held_cast(
            operand,
            (&type_name, target),
            trying,
            (site.context, &construct),
        );
    }
    if let (SnowflakeType::Float, SnowflakeType::Number { scale, .. }) =
        (operand.data_type, target.data_type)
    {
        log.facet(FLOAT_SCALE_FACET, &scale.to_string());
    }
    if operand.data_type == SnowflakeType::Null
        && (type_name == VARIANT_NAME
            || !trying && KIND_CAST_TARGETS.iter().any(|(name, _)| *name == type_name))
    {
        let _rule = cast_rule(CAST_SAME_TYPE, log);
        return Ok(Emitted::new(
            variant_null(log),
            SnowflakeType::SemiStructured,
        ));
    }
    if let Some((_, kind)) = KIND_CAST_TARGETS
        .iter()
        .find(|(name, _)| *name == type_name)
        .filter(|_| operand.data_type == SnowflakeType::SemiStructured && !trying)
    {
        let _rule = cast_rule(VARIANT_KIND_CAST, log);
        return Ok(Emitted {
            leaf_kind: operand.leaf_kind,
            ..Emitted::new(
                json_kind_cast(&operand.sql, kind, log),
                SnowflakeType::SemiStructured,
            )
        });
    }
    if type_name == VARIANT_NAME
        && !trying
        && (matches!(
            operand.data_type,
            SnowflakeType::Varchar
                | SnowflakeType::Boolean
                | SnowflakeType::Float
                | SnowflakeType::Number { .. }
                | SnowflakeType::Date
                | SnowflakeType::TimestampNtz { .. }
                | SnowflakeType::TimestampLtz { .. }
        ) || (matches!(operand.data_type, SnowflakeType::TimestampTz { .. })
            && operand.utc_offset))
    {
        let _rule = cast_rule(TO_VARIANT_RULE, log);
        return to_variant(operand, &construct, site.context);
    }
    if operand.data_type == SnowflakeType::Varchar
        && matches!(
            target.data_type,
            SnowflakeType::TimestampTz { .. } | SnowflakeType::TimestampLtz { .. }
        )
    {
        let mut result = zoned_text(
            &operand,
            target.data_type,
            trying,
            (site.context, &construct),
        )
        .map_err(refuse)?;
        if !trying
            && operand_node.get("column").is_some()
            && matches!(
                target.data_type,
                SnowflakeType::TimestampTz { precision: 9 }
            )
        {
            let checked = marked(AUTO_INSTANT_ID, &[&operand.sql], &[], log).map_err(refuse)?;
            let wall = marked(AUTO_STAMP_ID, &[&operand.sql], &[], log).map_err(refuse)?;
            result.literal_clock = Some(format!("CASE WHEN {checked} IS NOT NULL THEN {wall} END"));
        }
        return Ok(result);
    }
    if operand.data_type == SnowflakeType::SemiStructured {
        let sql = variant_cast(
            &operand,
            (&type_name, target),
            trying,
            (site.context, &construct),
        )
        .map_err(refuse)?;
        let mut result = Emitted::new(sql, target.data_type);
        if type_name == VARIANT_NAME && !trying {
            result.leaf_kind = operand.leaf_kind;
        }
        return Ok(result);
    }
    let sql = cast_sql(&operand, target, trying, (site.context, &construct)).map_err(refuse)?;
    let literal_clock = match (operand.data_type, target.data_type) {
        (SnowflakeType::Null, SnowflakeType::TimestampTz { precision }) => {
            Some(cast("NULL", SnowflakeType::TimestampNtz { precision }, log).map_err(refuse)?)
        }
        _ => None,
    };
    Ok(Emitted {
        literal_clock,
        temporal_scalar: match (operand.data_type, target.data_type) {
            (
                SnowflakeType::TimestampNtz { precision: from },
                SnowflakeType::TimestampLtz { precision },
            ) if from <= precision && !trying => Some(operand.sql),
            _ => None,
        },
        utc_offset: zoned_in_utc((operand.data_type, operand.utc_offset), target.data_type),
        declared: operand.declared.clone(),
        not_null: (operand.not_null || operand.literal.is_some()) && !trying,
        ..Emitted::new(sql, target.data_type)
    })
}

/// Explicit casts that return the input's scale or preserve a zoned instant.
fn temporal_pair(
    (node, operand): (&Value, &Emitted),
    to: SnowflakeType,
    (context, construct): (&Context<'_>, &Construct),
) -> Result<Option<Emitted>, Refusal> {
    use SnowflakeType::{
        Boolean, Date, Float, Number, Time, TimestampLtz, TimestampNtz, TimestampTz,
    };
    let from = operand.data_type;
    let log = context.log;
    let scale = match (from, to) {
        (TimestampLtz { precision: 9 }, SnowflakeType::Varchar)
            if let Some(name) = node.pointer("/column/name").and_then(identifier_name)
                && log
                    .divergence_uses()
                    .iter()
                    .any(|usage| usage.id == TIMESTAMP_TZ_SUBMICRO)
                && context
                    .ctes
                    .iter()
                    .flat_map(|(_, columns)| columns)
                    .any(|c| c.name == name && c.data_type == from) =>
        {
            return Err(outside_conditions(
                construct.clone(),
                "a projected TIMESTAMP_LTZ(9) can lose fractional digits before formatting"
                    .to_owned(),
            ));
        }
        (
            Boolean | Float,
            Date | Time { .. } | TimestampLtz { .. } | TimestampNtz { .. } | TimestampTz { .. },
        )
        | (
            Date | Time { .. } | TimestampLtz { .. } | TimestampNtz { .. } | TimestampTz { .. },
            Boolean | Float | Number { .. },
        )
        | (Number { .. }, Date | Time { .. })
        | (Time { .. }, Date | TimestampLtz { .. } | TimestampNtz { .. } | TimestampTz { .. })
        | (Date, Time { .. })
        | (Boolean, Float)
        | (Float, Boolean) => {
            return Err(outside_conditions(
                construct.clone(),
                format!("Snowflake rejects CAST from {from} to {to} (error 1007)"),
            ));
        }
        (TimestampLtz { precision: 9 }, TimestampTz { precision: 9 })
        | (TimestampTz { precision: 9 }, TimestampLtz { precision: 9 }) => {
            let _rule = cast_rule(CAST_TEMPORAL, log);
            diverge(context, SESSION_TIMEZONE_UTC, construct)?;
            return Ok(Some(Emitted {
                utc_offset: matches!(to, TimestampTz { .. }),
                ..Emitted::new(operand.sql.clone(), to)
            }));
        }
        (
            Number { scale, .. },
            TimestampNtz { precision: 0 | 9 }
            | TimestampLtz { precision: 9 }
            | TimestampTz { precision: 9 },
        ) if scale <= MICROSECOND_DIGITS => scale,
        _ => return Ok(None),
    };
    let _rule = cast_rule(CAST_TEMPORAL, log);
    diverge(context, TIMESTAMP_RANGE, construct)?;
    let epoch = if scale == 0 {
        super::temporal::integer_epoch(operand, scale, log)
            .map_err(|reason| outside_conditions(construct.clone(), reason))?
    } else {
        let units = format!(
            "(CAST({} AS DECIMAL(38,{scale})) * {})",
            operand.sql,
            10_u64.pow(u32::from(scale))
        );
        epoch_to_timestamp(&units, scale, log)
    };
    let data_type = match to {
        TimestampLtz { .. } => TimestampLtz { precision: scale },
        TimestampTz { .. } => TimestampTz { precision: scale },
        _ => return Ok(Some(Emitted::new(epoch, TimestampNtz { precision: scale }))),
    };
    diverge(context, SESSION_TIMEZONE_UTC, construct)?;
    Ok(Some(Emitted {
        utc_offset: matches!(to, TimestampTz { .. }),
        ..Emitted::new(utc_zoned(&epoch, log), data_type)
    }))
}

/// The SQL casting `operand` to the type named `type_name`, as CAST or TRY_CAST does.
pub(crate) fn cast_to(
    operand: &Emitted,
    type_name: &str,
    trying: bool,
    (context, construct): (&Context<'_>, &Construct),
) -> Result<String, String> {
    let target = cast_target(type_name, &ProvenanceLog::default())?;
    cast_sql(operand, target, trying, (context, construct))
}

/// Activates a cast rule, which relies on the target type `cast_target` resolved.
fn cast_rule<'a>(id: &str, log: &'a ProvenanceLog) -> RuleScope<'a> {
    let scope = log.rule(id);
    log.typing(CAST_TARGET);
    scope
}

/// Read a constructor directly before its intermediate type is lost.
fn direct_text(node: &Value, site: Site<'_>) -> Result<Option<Emitted>, Refusal> {
    if let Some(result) = super::structured::read(node, super::structured::Read::ArrayText, site) {
        return result.map(Some);
    }
    for read in [
        uuid_text,
        ip_text,
        decfloat_text,
        decimal_projection,
        super::intervals::qualified_text,
        super::periods::period_text,
    ] {
        if let Some(sql) = read(node, site)? {
            return Ok(Some(Emitted::new(sql, SnowflakeType::Varchar)));
        }
    }
    Ok(None)
}

/// Keep the exponent separate from the significand so even an extreme exponent needs only 38 digits.
fn decimal_projection(node: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
    let expr = node.pointer("/paren/this").unwrap_or(node);
    let add = expr.get("add");
    let Some((input, target)) = super::structured::plain_cast(add.map_or(expr, |a| &a["left"]))
    else {
        return Ok(None);
    };
    if !matches!(data_type_name(target).as_deref(), Some("DECFLOAT")) {
        return Ok(None);
    }
    let _rule = cast_rule(CAST_PARSED_TEXT, site.context.log);
    let value = convert_expression(input, site)?;
    if value.data_type != SnowflakeType::Varchar {
        return Ok(None);
    }
    let invalid = raised(&tagged_message(
        sqlbabel_diagnostics::failures::constants::NUMBER_NOT_RECOGNIZED,
        "Invalid decimal text",
    ));
    let unsupported = raised("DECFLOAT outside exact decimal text bounds");
    let rendered = format!(
        "list_transform([lower(trim({}))], lambda s: CASE WHEN s IS NULL THEN NULL \
         WHEN s IN ('nan', 'inf', '-inf') THEN {invalid} \
         WHEN regexp_full_match(s, '[+-]?[0-9]+([.][0-9]+)?(e[+-]?[0-9]{{1,4}})?') THEN \
         list_transform([split_part(ltrim(s, '+-'), 'e', 1)], lambda m: \
         list_transform([ltrim(replace(m, '.', ''), '0')], lambda d: CASE WHEN d = '' THEN '0' ELSE \
         list_transform([(left(d, 38)::HUGEINT + if(substr(d, 39, 1) >= '5', 1, 0))::VARCHAR], lambda r: \
         list_transform([len(d) - len(split_part(m, '.', 2)) + coalesce(nullif(split_part(s, 'e', 2), '')::INT, 0) \
                         + if(len(r) > 38, 1, 0)], lambda p: \
         list_transform([rtrim(r, '0')], lambda digits: if(starts_with(s, '-'), '-', '') || CASE \
         WHEN abs(p - 1) > 9999 THEN {unsupported} \
         WHEN p > 38 OR len(digits) - p > 37 THEN \
           left(digits, 1) || if(len(digits) > 1, '.' || substr(digits, 2), '') || 'e' || (p - 1)::VARCHAR \
         WHEN p <= 0 THEN '0.' || repeat('0', -p) || digits \
         WHEN p >= len(digits) THEN digits || repeat('0', p - len(digits)) \
         ELSE left(digits, p) || '.' || substr(digits, p + 1) END)[1])[1])[1] END)[1])[1] \
         ELSE {unsupported} END)[1]",
        value.sql
    );
    let Some(add) = add else {
        return Ok(Some(rendered));
    };
    let integer = convert_expression(&add["right"], site)?;
    if !matches!(integer.data_type, SnowflakeType::Number { scale: 0, .. }) {
        return Ok(None);
    }
    Ok(Some(format!(
        "rtrim(rtrim((list_transform([{rendered}], lambda v: CASE WHEN v IS NULL THEN NULL \
         WHEN regexp_full_match(v, '-?[0-9]{{1,8}}([.][0-9]{{1,30}})?') THEN v::DECIMAL(38,30) \
         ELSE {unsupported} END)[1] + ({})::DECIMAL(38,30))::VARCHAR, '0'), '.')",
        integer.sql
    )))
}

/// Keep decimal digits as text until the immediate VARCHAR cast or NULL test.
pub(super) fn decfloat_text(node: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
    let (args, trying) = if let Some(args) = builtin(node, "TRY_TO_DECFLOAT", site) {
        (args, true)
    } else if let Some(args) = builtin(node, "TO_DECFLOAT", site) {
        (args, false)
    } else {
        return Ok(None);
    };
    let _rule = cast_rule(CAST_PARSED_TEXT, site.context.log);
    let [input, rest @ ..] = args else {
        return Ok(None);
    };
    let value = convert_expression(input, site)?;
    if value.data_type != SnowflakeType::Varchar {
        return Ok(None);
    }
    let unsupported = raised("DECFLOAT outside exact decimal text bounds");
    let body = match rest {
        [mask] if !trying && matches!(convert_expression(mask, site)?.literal, Some(Literal::Text(mask)) if mask == GROUPED_NUMBER_MASK) => {
            "WHEN regexp_full_match(s, '[0-9],[0-9]{3}[.][0-9]') THEN rtrim(rtrim(CAST(CAST(replace(s, ',', '') AS DECIMAL(5,1)) AS VARCHAR), '0'), '.')".to_owned()
        }
        [] => {
            let invalid = if trying { "NULL".to_owned() } else {
                raised(&tagged_message(sqlbabel_diagnostics::failures::constants::NUMBER_NOT_RECOGNIZED, "Invalid decimal text"))
            };
            format!("WHEN regexp_full_match(s, '[eE][+-]?[0-9]*') THEN '0' \
                WHEN regexp_full_match(s, '[a-zA-Z]*|[+-]?[iI][nN][fF]') THEN {invalid} \
                WHEN regexp_full_match(s, '-?(0|[1-9][0-9]*)([.][0-9]+)?') \
                AND len(replace(ltrim(s, '-'), '.', '')) <= 38 THEN \
                CASE WHEN regexp_full_match(s, '-?0([.]0+)?') THEN '0' \
                WHEN contains(s, '.') THEN rtrim(rtrim(s, '0'), '.') ELSE s END \
                WHEN regexp_full_match(s, '-?[1-9][0-9]{{0,16}}[.][0-9][eE][1-9]') THEN \
                replace(left(s, len(s) - 2), '.', '') || repeat('0', CAST(right(s, 1) AS INTEGER) - 1)")
        }
        _ => return Ok(None),
    };
    Ok(Some(format!(
        "list_transform([{}], lambda s: CASE WHEN s IS NULL THEN NULL {body} ELSE {unsupported} END)[1]",
        value.sql
    )))
}

pub(super) fn uuid_input(node: &Value) -> Option<&Value> {
    let (input, target) = super::structured::plain_cast(node)?;
    matches!(target["data_type"].as_str(), Some("uuid")).then_some(input)
}

/// Display preserves short groups, but equality compares each group's numeric value.
pub(super) fn uuid_cast(input: &Value, key: bool, site: Site<'_>) -> Result<String, Refusal> {
    use sqlbabel_diagnostics::failures::constants::{INVALID_UUID, VARIANT_NOT_CAST};
    let _rule = cast_rule(CAST_UUID, site.context.log);
    let value = convert_expression(input, site)?;
    let construct = node_construct("cast");
    let (text, code) = match value.data_type {
        SnowflakeType::Varchar => (format!("nullif({}, '')", value.sql), INVALID_UUID),
        SnowflakeType::SemiStructured
            if input.get("j_s_o_n_extract").is_some() && !value.is_variant_held() =>
        {
            diverge(site.context, JSON_FIDELITY, &construct)?;
            (
                format!("json_extract_string({}, '$')", value.sql),
                VARIANT_NOT_CAST,
            )
        }
        _ => {
            return Err(outside_conditions(
                construct,
                "Expected UUID text or a JSON string path".to_owned(),
            ));
        }
    };
    let invalid = raised(&tagged_message(code, "Invalid UUID"));
    let unsupported = raised("UUID outside the supported group widths");
    let result = if key {
        "array_to_string(list_transform(string_split(u, '-'), lambda g: ltrim(g, '0')), '-')"
    } else {
        "u"
    };
    Ok(format!(
        "list_transform([lower({text})], lambda u: CASE WHEN u IS NULL THEN NULL \
         WHEN regexp_full_match(u, '[0-9a-f]{{1,8}}(-[0-9a-f]{{1,4}}){{3}}-[0-9a-f]{{1,12}}') \
         THEN {result} WHEN regexp_full_match(u, '[+ 0-9a-f-]+') THEN CAST({unsupported} AS VARCHAR) \
         ELSE CAST({invalid} AS VARCHAR) END)[1]"
    ))
}

/// A short final group survives TO_UUID but becomes NULL under TRY_TO_UUID.
pub(super) fn uuid_text(node: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
    if let Some(input) = uuid_input(node) {
        return uuid_cast(input, false, site).map(Some);
    }
    let (input, trying) = if let Some([input]) = builtin(node, "TRY_TO_UUID", site) {
        (input, true)
    } else if let Some([input]) = builtin(node, "TO_UUID", site) {
        (input, false)
    } else {
        return Ok(None);
    };
    let _rule = cast_rule(CAST_TO_TEXT, site.context.log);
    let value = convert_expression(input, site)?;
    if value.data_type != SnowflakeType::Varchar {
        return Ok(None);
    }
    let (width, invalid) = if trying {
        ("12", "NULL".to_owned())
    } else {
        ("11,12", raised("TO_UUID outside the recorded text format"))
    };
    Ok(Some(format!(
        "list_transform([{}], lambda u: CASE WHEN u IS NULL THEN NULL \
         WHEN regexp_full_match(u, '[0-9a-fA-F]{{8}}(-[0-9a-fA-F]{{4}}){{3}}-[0-9a-fA-F]{{{width}}}') \
         THEN lower(u) ELSE CAST({invalid} AS VARCHAR) END)[1]",
        value.sql
    )))
}

/// A numeric clock field keeps the low digits that TIME result transport loses.
pub(super) fn clock_part_operand(value: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    if let Some((text, target)) = super::structured::plain_cast(value)
        && text.get("column").is_some()
        && let Some(name) = data_type_name(target)
        && matches!(name.as_str(), "TIME" | "TIME(9)")
        && let input = convert_expression(text, site)?
        && input.data_type == SnowflakeType::Varchar
    {
        let log = site.context.log;
        let _rule = cast_rule(CAST_TEXT_TIME, log);
        diverge(site.context, DATE_TEXT_SPELLING, &node_construct("cast"))?;
        return Ok(Emitted::new(
            text_to_time(
                &input.sql,
                (TimeFormat::AutoClockPart, 9),
                text_failure(false),
                log,
            ),
            SnowflakeType::Time { precision: 9 },
        ));
    }
    convert_expression(value, site)
}

fn cast_sql(
    operand: &Emitted,
    target: CastTarget,
    trying: bool,
    (context, construct): (&Context<'_>, &Construct),
) -> Result<String, String> {
    let log = context.log;
    let to = target.data_type;
    let local = match to {
        SnowflakeType::Date | SnowflakeType::TimestampNtz { .. } if !trying => {
            operand.local_literal()
        }
        _ => None,
    };
    let operand = local.as_ref().unwrap_or(operand);
    match (operand.data_type, to, &operand.literal) {
        (SnowflakeType::Null, _, _) => {
            let _rule = cast_rule(CAST_SAME_TYPE, log);
            Ok(bounded(cast("NULL", to, log)?, target, log))
        }
        (from @ SnowflakeType::Number { .. }, to, _) if trying && from == to => {
            let _rule = cast_rule(CAST_SAME_TYPE, log);
            Ok(operand.sql.clone())
        }
        (SnowflakeType::Varchar, SnowflakeType::Varchar, _) if trying => {
            let _rule = cast_rule(CAST_SAME_TYPE, log);
            Ok(match target.max_length {
                Some(max_length) => varchar_length_try(&operand.sql, max_length, log),
                None => operand.sql.clone(),
            })
        }
        (SnowflakeType::Varchar, SnowflakeType::Varchar, _) => {
            let _rule = cast_rule(CAST_SAME_TYPE, log);
            Ok(bounded(operand.sql.clone(), target, log))
        }
        (SnowflakeType::Varchar, SnowflakeType::Number { .. }, _) => {
            let _rule = cast_rule(CAST_PARSED_TEXT, log);
            text_to_number(
                &operand.sql,
                NumberText::Typed(to, text_failure(trying)),
                log,
            )
        }
        (SnowflakeType::Varchar, SnowflakeType::Float, literal) => {
            let _rule = cast_rule(CAST_PARSED_TEXT, log);
            let folded = match literal {
                Some(Literal::Text(text)) => float_literal(text, log),
                _ => None,
            };
            Ok(folded
                .unwrap_or_else(|| text_to_float(&operand.sql, (text_failure(trying), false), log)))
        }
        (SnowflakeType::Varchar, SnowflakeType::Boolean, _) => {
            let _rule = cast_rule(CAST_PARSED_TEXT, log);
            Ok(text_to_boolean(&operand.sql, text_failure(trying), log))
        }
        (SnowflakeType::Varchar, SnowflakeType::Time { precision }, literal) => {
            let _rule = cast_rule(CAST_TEXT_TIME, log);
            if let Some(Literal::Text(text)) = literal
                && proven_time_text(text)
            {
                return cast(
                    &string_literal(&time_literal(text, precision), log),
                    to,
                    log,
                );
            }
            time_submicro((operand.literal.as_ref(), precision), construct, context)
                .map_err(|refusal| refusal.reason)?;
            diverge(context, DATE_TEXT_SPELLING, construct).map_err(|refusal| refusal.reason)?;
            Ok(text_to_time(
                &operand.sql,
                (TimeFormat::Auto, precision),
                text_failure(trying),
                log,
            ))
        }
        (SnowflakeType::Time { precision: from }, SnowflakeType::Time { precision }, _) => {
            let _rule = cast_rule(TIME_CAST, log);
            Ok(match precision < from {
                true => truncate_time(&operand.sql, precision, log),
                false => operand.sql.clone(),
            })
        }
        (SnowflakeType::Time { .. }, SnowflakeType::Varchar, _) => {
            let _rule = cast_rule(TIME_CAST, log);
            Ok(bounded(time_text(&operand.sql, log), target, log))
        }
        (SnowflakeType::Varchar, _, Some(Literal::Text(text)))
            if is_temporal(to) && to != SnowflakeType::Date =>
        {
            let _rule = cast_rule(CAST_TEXT_LITERAL, log);
            timestamp_literal(text, to, (context, construct))
        }
        (SnowflakeType::Varchar, _, Some(Literal::Text(text))) => {
            let _rule = cast_rule(CAST_TEXT_LITERAL, log);
            text_literal_cast(text, to, log)
        }
        (SnowflakeType::Varchar, SnowflakeType::Date, _) => {
            let _rule = cast_rule(CAST_PARSED_TEXT, log);
            diverge(context, DATE_TEXT_SPELLING, construct).map_err(|refusal| refusal.reason)?;
            super::temporal::auto_date(&operand.sql, trying, log)
        }
        (SnowflakeType::Varchar, SnowflakeType::TimestampNtz { .. }, _) => {
            let _rule = cast_rule(CAST_TEXT_TIMESTAMP, log);
            diverge(context, TIMESTAMP_RANGE, construct).map_err(|refusal| refusal.reason)?;
            diverge(context, DATE_TEXT_SPELLING, construct).map_err(|refusal| refusal.reason)?;
            let parsed = marked(
                if trying {
                    TRY_AUTO_STAMP_ID
                } else {
                    AUTO_STAMP_ID
                },
                &[&operand.sql],
                &[],
                log,
            )?;
            temporal_cast(
                &parsed,
                (SnowflakeType::TimestampNtz { precision: 9 }, to),
                (context, construct),
            )
        }
        (
            from @ SnowflakeType::Number { .. },
            SnowflakeType::Number { .. } | SnowflakeType::Varchar,
            _,
        ) if trying => {
            let _rule = cast_rule(CAST_SAME_TYPE, log);
            invalid_try_cast(from, to, log)
        }
        (SnowflakeType::Float, SnowflakeType::Number { .. }, _) if trying => {
            let _rule = cast_rule(CAST_SAME_TYPE, log);
            invalid_try_cast(SnowflakeType::Float, to, log)
        }
        (from, _, _) if trying => Err(format!(
            "TRY_CAST of {from} to {to} has no proven conversion"
        )),
        (SnowflakeType::Float, SnowflakeType::Varchar, _) => {
            let _rule = cast_rule(CAST_TO_TEXT, log);
            Ok(bounded(float_to_text(&operand.sql, log), target, log))
        }
        (SnowflakeType::Float, SnowflakeType::Number { scale, .. }, _) if scale > 0 => {
            let _rule = cast_rule(CAST_NUMERIC, log);
            diverge(context, FLOAT_DECIMAL_DIGITS, construct).map_err(|refusal| refusal.reason)?;
            float_to_decimal(&operand.sql, to, log)
        }
        (SnowflakeType::TimestampNtz { precision }, SnowflakeType::Time { precision: 9 }, _) => {
            let _rule = cast_rule(CAST_TEMPORAL, log);
            let _time = log.rule(TIMESTAMP_TIME_RULE);
            Ok(timestamp_time(
                &operand.sql,
                precision > MICROSECOND_DIGITS,
                log,
            ))
        }
        (
            SnowflakeType::TimestampLtz { precision: 9 }
            | SnowflakeType::TimestampTz { precision: 9 }
            | SnowflakeType::TimestampNtz { precision: 9 },
            SnowflakeType::Varchar,
            _,
        ) => timestamp_text(operand, target, (context, construct)),
        (
            SnowflakeType::TimestampLtz { precision },
            SnowflakeType::TimestampNtz { .. }
            | SnowflakeType::Date
            | SnowflakeType::Time { precision: 9 },
            _,
        ) => local_timestamp_cast(&operand.sql, (precision, to), (context, construct)),
        (SnowflakeType::TimestampTz { precision }, SnowflakeType::Time { precision: 9 }, _)
            if operand.utc_offset || (!trying && operand.literal_clock.is_some()) =>
        {
            let _rule = cast_rule(CAST_UTC_ZONED, log);
            let _time = log.rule(TIMESTAMP_TIME_RULE);
            rely_on_declared(&operand.declared, construct, context)
                .map_err(|refusal| refusal.reason)?;
            let clock = operand
                .literal_clock
                .clone()
                .unwrap_or_else(|| utc_wall_time(&operand.sql, log));
            Ok(timestamp_time(&clock, precision > MICROSECOND_DIGITS, log))
        }
        (
            SnowflakeType::TimestampTz { precision },
            SnowflakeType::TimestampNtz { .. } | SnowflakeType::Date,
            _,
        ) if operand.utc_offset => {
            let _rule = cast_rule(CAST_UTC_ZONED, log);
            rely_on_declared(&operand.declared, construct, context)
                .map_err(|refusal| refusal.reason)?;
            nanosecond_range(to, (context, construct))?;
            temporal_cast(
                &utc_wall_time(&operand.sql, log),
                (SnowflakeType::TimestampNtz { precision }, to),
                (context, construct),
            )
        }
        (
            SnowflakeType::TimestampTz { precision },
            SnowflakeType::TimestampNtz { .. } | SnowflakeType::Date,
            _,
        ) if operand.zone.is_some() => {
            let _rule = cast_rule(CAST_UTC_ZONED, log);
            let zone = operand.zone.as_deref().unwrap_or_default();
            let wall = SnowflakeType::TimestampNtz {
                precision: precision.min(MICROSECOND_DIGITS),
            };
            temporal_cast(
                &utc_to_zone(&utc_wall_time(&operand.sql, log), zone, wall, log),
                (wall, to),
                (context, construct),
            )
        }
        (from, _, _) if from != to && is_temporal(from) && is_temporal(to) => {
            let _rule = cast_rule(CAST_TEMPORAL, log);
            temporal_cast(&operand.sql, (from, to), (context, construct))
        }
        (from, _, _) => strict_cast(operand, from, target, log),
    }
}

/// Read LTZ in the session zone. Calendar fields need only DuckDB's microsecond wall clock.
fn local_timestamp_cast(
    sql: &str,
    (precision, to): (u8, SnowflakeType),
    (context, construct): (&Context<'_>, &Construct),
) -> Result<String, String> {
    let log = context.log;
    let _rule = cast_rule(CAST_UTC_ZONED, log);
    diverge(context, SESSION_TIMEZONE_UTC, construct).map_err(|refusal| refusal.reason)?;
    let wall = utc_wall_time(sql, log);
    if matches!(to, SnowflakeType::Time { .. }) {
        let _time = log.rule(TIMESTAMP_TIME_RULE);
        return Ok(timestamp_time(&wall, false, log));
    }
    nanosecond_range(to, (context, construct))?;
    let precision = if to == SnowflakeType::Date {
        precision.min(MICROSECOND_DIGITS)
    } else {
        precision
    };
    temporal_cast(
        &wall,
        (SnowflakeType::TimestampNtz { precision }, to),
        (context, construct),
    )
}

/// Relies on timestamp_range for a naive target held in DuckDB nanoseconds, whose range is narrower.
fn nanosecond_range(
    target: SnowflakeType,
    (context, construct): (&Context<'_>, &Construct),
) -> Result<(), String> {
    match target {
        SnowflakeType::TimestampNtz { precision } if precision > MICROSECOND_DIGITS => {
            diverge(context, TIMESTAMP_RANGE, construct).map_err(|refusal| refusal.reason)
        }
        _ => Ok(()),
    }
}

/// Text cut to a VARCHAR(n) target's length raises an error, as in Snowflake.
fn bounded(sql: String, target: CastTarget, log: &ProvenanceLog) -> String {
    match target.max_length {
        Some(max_length) if target.data_type == SnowflakeType::Varchar => {
            varchar_length_check(&sql, max_length, log)
        }
        _ => sql,
    }
}

fn strict_cast(
    operand: &Emitted,
    from: SnowflakeType,
    target: CastTarget,
    log: &ProvenanceLog,
) -> Result<String, String> {
    let to = target.data_type;
    match (from, to) {
        (SnowflakeType::Number { .. }, SnowflakeType::Varchar) => {
            let _rule = cast_rule(CAST_TO_TEXT, log);
            Ok(bounded(number_text(&operand.sql, from, log)?, target, log))
        }
        (SnowflakeType::Boolean | SnowflakeType::Date, SnowflakeType::Varchar) => {
            let _rule = cast_rule(CAST_TO_TEXT, log);
            Ok(bounded(cast(&operand.sql, to, log)?, target, log))
        }
        _ if from == to => {
            let _rule = cast_rule(CAST_SAME_TYPE, log);
            cast(&operand.sql, to, log)
        }
        (SnowflakeType::Number { .. }, SnowflakeType::Float) => {
            let _rule = cast_rule(CAST_NUMERIC, log);
            let sql = cast(&operand.sql, to, log)?;
            Ok(marked_as(
                "snowflake.number_to_float",
                (&[operand.sql.as_str()], &[from]),
                &sql,
                log,
            )
            .unwrap_or(sql))
        }
        (SnowflakeType::Number { .. }, SnowflakeType::Number { .. })
        | (SnowflakeType::Float, SnowflakeType::Number { scale: 0, .. }) => {
            let _rule = cast_rule(CAST_NUMERIC, log);
            cast(&operand.sql, to, log)
        }
        (SnowflakeType::Boolean, SnowflakeType::Number { .. }) => {
            let _rule = cast_rule(CAST_BOOLEAN, log);
            boolean_to_number(&operand.sql, to, log)
        }
        (SnowflakeType::Number { .. }, SnowflakeType::Boolean) => {
            let _rule = cast_rule(CAST_BOOLEAN, log);
            Ok(number_to_boolean(&operand.sql, log))
        }
        _ => Err(format!("casting {from} to {to} has no proven conversion")),
    }
}

/// A NUMBER as text, a NUMBER(p,p) widened by one whole digit so DuckDB keeps its leading zero.
pub(crate) fn number_text(
    sql: &str,
    from: SnowflakeType,
    log: &ProvenanceLog,
) -> Result<String, String> {
    match from {
        SnowflakeType::Number { precision, scale }
            if precision == scale && precision >= MAX_PRECISION =>
        {
            Err(format!(
                "{from} as text: DuckDB writes it without the leading zero Snowflake writes, and has \
                 no wider DECIMAL to keep it"
            ))
        }
        SnowflakeType::Number { precision, scale } if precision == scale => {
            let widened = SnowflakeType::Number {
                precision: precision + 1,
                scale,
            };
            cast(&cast(sql, widened, log)?, SnowflakeType::Varchar, log)
        }
        _ => cast(sql, SnowflakeType::Varchar, log),
    }
}

/// TO_NUMBER, TO_DECIMAL, TO_NUMERIC and their TRY_ forms of text, as CAST or TRY_CAST to NUMBER.
pub(crate) fn to_number_call(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let [value, sizes @ ..] = arguments else {
        return Err(refuse(format!("{name} without an argument")));
    };
    let (format, sizes) = match sizes {
        [mask, _, _] => {
            let Some(Literal::Text(mask)) = convert_expression(mask, site)?.literal else {
                return Err(refuse(format!("{name} with a non-literal format")));
            };
            (Some(mask), &sizes[1..])
        }
        _ => (None, sizes),
    };
    let mut digits: Vec<String> = Vec::with_capacity(sizes.len());
    for size in sizes {
        match number_literal_text(size) {
            Some(text) if is_unsigned_integer(&text) => digits.push(text),
            _ => {
                return Err(refuse(format!(
                    "{name} with a format or a non-literal size"
                )));
            }
        }
    }
    let type_name = match digits.as_slice() {
        [] => "NUMBER(38,0)".to_owned(),
        [precision] => format!("NUMBER({precision},0)"),
        [precision, scale] => format!("NUMBER({precision},{scale})"),
        _ => return Err(refuse(format!("{name} with these arguments"))),
    };
    let target = cast_target(&type_name, &ProvenanceLog::default()).map_err(refuse)?;
    let operand = convert_expression(value, site)?;
    let trying = name.starts_with("TRY_");
    if let Some(mask) = format {
        let log = site.context.log;
        let _rule = log.rule(GROUPED_NUMBER);
        let (pattern, digits) = match (trying, mask.as_str()) {
            (false, GROUPED_NUMBER_MASK) => ("[0-9],[0-9]{3}[.][0-9]", "s"),
            (true, CURRENCY_NUMBER_MASK) => ("[$][0-9],[0-9]{3}[.][0-9]{2}", "substr(s, 2)"),
            _ => return Err(refuse(format!("{name} with an unsupported number format"))),
        };
        if !matches!(
            operand.data_type,
            SnowflakeType::Varchar | SnowflakeType::Null
        ) {
            return Err(refuse(format!(
                "{name} with a format on a non-text operand"
            )));
        }
        let outside = raised("Number text outside the recorded grouped format");
        let normalized = format!(
            "list_transform([{}], lambda s: CASE WHEN s IS NULL THEN NULL WHEN regexp_full_match(s, '{pattern}') THEN replace({digits}, ',', '') ELSE CAST({outside} AS VARCHAR) END)[1]",
            operand.sql
        );
        let sql = text_to_number(
            &normalized,
            NumberText::Typed(target.data_type, text_failure(trying)),
            log,
        )
        .map_err(refuse)?;
        return Ok(Emitted::new(sql, target.data_type));
    }
    if operand.data_type == SnowflakeType::SemiStructured && !operand.is_variant_held() && !trying {
        let sql = variant_cast(
            &operand,
            (&type_name, target),
            false,
            (site.context, construct),
        )
        .map_err(refuse)?;
        return Ok(Emitted::new(sql, target.data_type));
    }
    let numeric = matches!(
        operand.data_type,
        SnowflakeType::Number { .. } | SnowflakeType::Float
    );
    if !(matches!(
        operand.data_type,
        SnowflakeType::Varchar | SnowflakeType::Null
    ) || trying && numeric)
    {
        return Err(refuse(format!("{name} of {}", operand.data_type)));
    }
    site.context.log.equivalence(TO_NUMBER_PAIR);
    let sql = cast_sql(&operand, target, trying, (site.context, construct)).map_err(refuse)?;
    Ok(Emitted::new(sql, target.data_type))
}

fn invalid_try_cast(
    from: SnowflakeType,
    to: SnowflakeType,
    log: &ProvenanceLog,
) -> Result<String, String> {
    let message =
        format!("Function TRY_CAST cannot be used with arguments of types {from} and {to}");
    cast(
        &raised(&tagged_message(INVALID_TRY_CAST, &message)),
        to,
        log,
    )
}

/// TO_DOUBLE and TRY_TO_DOUBLE of text, as CAST or TRY_CAST to FLOAT.
pub(crate) fn to_double_call(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let [value] = arguments else {
        return Err(refuse(format!("{name} with a format or these arguments")));
    };
    let operand = convert_expression(value, site)?;
    if operand.data_type == SnowflakeType::Float && name.starts_with("TRY_") {
        let _rule = site.context.log.rule(FLOAT_TO_DOUBLE);
        return Ok(operand);
    }
    if matches!(operand.data_type, SnowflakeType::Number { .. }) && name.starts_with("TRY_") {
        let _rule = site.context.log.rule(FLOAT_TO_DOUBLE);
        let sql = invalid_try_cast(operand.data_type, SnowflakeType::Float, site.context.log)
            .map_err(refuse)?;
        return Ok(Emitted::new(sql, SnowflakeType::Float));
    }
    if matches!(name, "TO_DOUBLE")
        && operand.data_type == SnowflakeType::SemiStructured
        && builtin(value, "PARSE_JSON", site).is_some()
    {
        let log = site.context.log;
        let _rule = log.rule(VARIANT_CAST);
        let input = operand.sql;
        let cast = sqlbabel_blocks::semi_structured::main::json_scalar::json_scalar(
            "j",
            SnowflakeType::Float,
            log,
        )
        .map_err(refuse)?;
        return Ok(Emitted::new(
            format!(
                "list_transform([{input}], lambda j: CASE WHEN json_type(j) = 'BOOLEAN' \
                     THEN CAST(CAST(j AS BOOLEAN) AS DOUBLE) ELSE {cast} END)[1]"
            ),
            SnowflakeType::Float,
        ));
    }
    if !matches!(
        operand.data_type,
        SnowflakeType::Varchar | SnowflakeType::Null
    ) {
        return Err(refuse(format!("{name} of {}", operand.data_type)));
    }
    site.context.log.equivalence(TO_DOUBLE_PAIR);
    let target = cast_target("FLOAT", &ProvenanceLog::default()).map_err(refuse)?;
    let trying = name.starts_with("TRY_");
    let sql = cast_sql(&operand, target, trying, (site.context, construct)).map_err(refuse)?;
    Ok(Emitted::new(sql, SnowflakeType::Float))
}

/// TO_BOOLEAN and TRY_TO_BOOLEAN of text, as CAST and TRY_CAST to BOOLEAN.
pub(crate) fn to_boolean_call(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TO_BOOLEAN_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let [value] = arguments else {
        return Err(refuse(format!("{name} with these arguments")));
    };
    let operand = convert_expression(value, site)?;
    if matches!(operand.data_type, SnowflakeType::Number { .. }) && !name.starts_with("TRY_") {
        return Ok(Emitted::new(
            format!("({} <> 0)", operand.sql),
            SnowflakeType::Boolean,
        ));
    }
    if !matches!(
        operand.data_type,
        SnowflakeType::Varchar | SnowflakeType::Null
    ) {
        return Err(refuse(format!("{name} of {}", operand.data_type)));
    }
    let target = cast_target("BOOLEAN", &ProvenanceLog::default()).map_err(refuse)?;
    let trying = name.starts_with("TRY_");
    let sql = cast_sql(&operand, target, trying, (site.context, construct)).map_err(refuse)?;
    Ok(Emitted::new(sql, SnowflakeType::Boolean))
}

/// TO_VARCHAR and TO_CHAR without a format, as CAST to VARCHAR; TO_VARCHAR of a VARIANT as its text.
pub(crate) fn to_varchar_call(
    name: &str,
    value: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if let Some(sql) = ip_text(value, site)? {
        return Ok(Emitted::new(sql, SnowflakeType::Varchar));
    }
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let operand = convert_held(value, site)?;
    if let (Some(local), Some(text)) = (operand.local_literal(), &operand.clock_text) {
        let _rule = site
            .context
            .log
            .rule(crate::snowflake::conversion::constants::TEMPORAL_TEXT_FORMAT);
        return Ok(written_clock(&local.sql, text, None));
    }
    let variant_text = name == VARIANT_TEXT_FUNCTION
        || super::temporal_functions::builtin(value, "PARSE_JSON", site).is_some();
    if operand.is_variant_held() && variant_text {
        let target = cast_target("VARCHAR", &ProvenanceLog::default()).map_err(refuse)?;
        return held_cast(
            operand,
            ("VARCHAR", target),
            false,
            (site.context, construct),
        );
    }
    if operand.is_variant_held() {
        return Err(refuse(format!("{name} of a VARIANT has no recording")));
    }
    if operand.data_type == SnowflakeType::SemiStructured {
        if !variant_text {
            return Err(refuse(format!("{name} of a VARIANT has no recording")));
        }
        let _rule = site.context.log.rule(VARIANT_TO_VARCHAR);
        diverge(site.context, JSON_FIDELITY, construct)?;
        return Ok(Emitted::new(
            varchar_of_variant(
                &rendered_json(&operand, site.context.log),
                construct,
                site.context.log,
            )?,
            SnowflakeType::Varchar,
        ));
    }
    site.context.log.equivalence(TO_VARCHAR_PAIR);
    let target = cast_target("VARCHAR", &ProvenanceLog::default()).map_err(refuse)?;
    let sql = cast_sql(&operand, target, false, (site.context, construct)).map_err(refuse)?;
    Ok(Emitted::new(sql, SnowflakeType::Varchar))
}

fn is_unsigned_integer(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// A CAST of a string literal, possibly parenthesised: the literal's text and the cast's target type.
pub(crate) fn literal_cast(node: &Value) -> Option<(String, SnowflakeType)> {
    let (kind, payload) = node_kind(node)?;
    match kind {
        "paren" => literal_cast(payload.get("this")?),
        "cast" => {
            let (literal, literal_payload) = node_kind(payload.get("this")?)?;
            let text = match (literal, literal_payload.get("literal_type")?.as_str()?) {
                ("literal", LITERAL_STRING) => literal_payload.get("value")?.as_str()?,
                _ => return None,
            };
            let name = data_type_name(payload.get("to")?)?;
            match cast_target(&name, &ProvenanceLog::default()) {
                Ok(target) => Some((text.to_owned(), target.data_type)),
                Err(_) => None,
            }
        }
        _ => None,
    }
}

/// The digits of a number literal, with a leading minus when negated.
pub(crate) fn number_literal_text(node: &Value) -> Option<String> {
    let (kind, payload) = node_kind(node)?;
    match kind {
        "neg" => number_literal_text(payload.get("this")?).map(|digits| format!("-{digits}")),
        "literal" => match payload.get("literal_type")?.as_str()? {
            LITERAL_NUMBER => payload.get("value")?.as_str().map(str::to_owned),
            _ => None,
        },
        _ => None,
    }
}

/// An integer literal as Snowflake writes it as text: no plus sign, leading zero or negative zero.
fn is_written_integer(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    is_unsigned_integer(digits) && !(digits.starts_with('0') && text.len() > 1)
}

fn is_plain_decimal(text: &str) -> bool {
    let body = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (whole, fraction) = body.split_once('.').unwrap_or((body, ""));
    (!whole.is_empty() || !fraction.is_empty())
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_float_spelling(text: &str) -> bool {
    let (mantissa, exponent) = text
        .split_once(['e', 'E'])
        .map_or((text, None), |(mantissa, exponent)| {
            (mantissa, Some(exponent))
        });
    let exponent_ok = exponent.is_none_or(|exponent| {
        let digits = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    });
    is_plain_decimal(mantissa) && exponent_ok
}

fn with_leading_zero(text: &str) -> String {
    let (sign, unsigned) = text
        .strip_prefix('-')
        .map_or(("", text), |unsigned| ("-", unsigned));
    match unsigned.strip_prefix('.') {
        Some(fraction) => format!("{sign}0.{fraction}"),
        None => text.to_owned(),
    }
}

fn number_literal_cast(
    text: &str,
    to: SnowflakeType,
    log: &ProvenanceLog,
) -> Result<String, String> {
    match to {
        SnowflakeType::Number { .. } if is_plain_decimal(text) => {
            cast(&with_leading_zero(text), to, log)
        }
        SnowflakeType::Float if is_float_spelling(text) => cast(&with_leading_zero(text), to, log),
        SnowflakeType::Varchar if is_written_integer(text) => Ok(string_literal(text, log)),
        SnowflakeType::Varchar
            if is_plain_decimal(text)
                && text.contains('.')
                && text.bytes().filter(u8::is_ascii_digit).count()
                    <= usize::from(MAX_PRECISION) =>
        {
            let digits = text.trim_start_matches(['+', '-']);
            let whole = digits.trim_start_matches('0');
            let canonical = with_leading_zero(whole);
            let value = canonical.trim_end_matches('0').trim_end_matches('.');
            let sign = if text.starts_with('-')
                && value.bytes().any(|digit| matches!(digit, b'1'..=b'9'))
            {
                "-"
            } else {
                ""
            };
            Ok(string_literal(&format!("{sign}{value}"), log))
        }
        _ => Err(format!(
            "casting the literal {text} to {to} has no proven conversion"
        )),
    }
}

fn text_literal_cast(text: &str, to: SnowflakeType, log: &ProvenanceLog) -> Result<String, String> {
    let literal = string_literal(text, log);
    match to {
        SnowflakeType::Number { .. } if is_plain_decimal(text) => cast(&literal, to, log),
        SnowflakeType::Float if is_float_spelling(text) => cast(&literal, to, log),
        SnowflakeType::Boolean if text.eq_ignore_ascii_case(TRUE_TEXT) => Ok("TRUE".to_owned()),
        SnowflakeType::Boolean if text.eq_ignore_ascii_case(FALSE_TEXT) => Ok("FALSE".to_owned()),
        SnowflakeType::Date if is_iso_date(text) => cast(&literal, to, log),
        SnowflakeType::Date => match literal_date(text) {
            Some(date) => cast(&string_literal(date, log), to, log),
            None => Err(format!(
                "casting the text '{text}' to {to} has no proven conversion"
            )),
        },
        other => Err(format!(
            "casting the text '{text}' to {other} has no proven conversion"
        )),
    }
}

/// A proven time text as `HH:MM:SS[.f]`, its fraction truncated to `precision` digits.
fn time_literal(text: &str, precision: u8) -> String {
    let fields: Vec<&str> = text.trim_matches(' ').split(':').collect();
    let (second, fraction) = fields.get(2).map_or(("0", ""), |second| {
        second.split_once('.').unwrap_or((second, ""))
    });
    let fraction = &fraction[..fraction.len().min(usize::from(precision))];
    let clock = format!("{:0>2}:{:0>2}:{second:0>2}", fields[0], fields[1]);
    match fraction.is_empty() {
        true => clock,
        false => format!("{clock}.{fraction}"),
    }
}

fn with_arguments(base: &str, arguments: &[Option<u64>]) -> String {
    let present: Vec<String> = arguments.iter().flatten().map(u64::to_string).collect();
    match present.is_empty() {
        true => base.to_owned(),
        false => format!("{base}({})", present.join(",")),
    }
}

/// Whether a serialised type is a structured ARRAY, OBJECT or MAP, with element or field types.
fn is_structured(data_type: &Value) -> bool {
    data_type
        .get("data_type")
        .and_then(Value::as_str)
        .is_some_and(|kind| STRUCTURED_KINDS.contains(&kind))
}

/// The Snowflake spelling of a structured type's fields, `<name> <type> [NOT NULL]`.
fn field_names(fields: &[Value]) -> Option<Vec<String>> {
    let mut names: Vec<String> = Vec::new();
    for field in fields {
        let [name, data_type, not_null] = field.as_array()?.as_slice() else {
            return None;
        };
        let suffix = match not_null.as_bool()? {
            true => " NOT NULL",
            false => "",
        };
        names.push(format!(
            "{} {}{suffix}",
            name.as_str()?,
            data_type_name(data_type)?
        ));
    }
    Some(names)
}

/// A serialised `named` type as the common or custom type it denotes, or none for another type.
pub(crate) fn unnamed_type(data_type: &Value) -> Option<Value> {
    let unnamed: DataType = match serde_json::from_value::<DataType>(data_type.clone()) {
        Ok(written) => written.unnamed()?,
        Err(_) => return None,
    };
    Some(serde_json::to_value(unnamed).unwrap_or_default())
}

/// The Snowflake spelling of a serialised cast target type.
pub(crate) fn data_type_name(data_type: &Value) -> Option<String> {
    let object = data_type.as_object()?;
    let number = |name: &str| object.get(name).and_then(Value::as_u64);
    let zoned = object
        .get("timezone")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Some(match object.get("data_type")?.as_str()? {
        "custom" => object.get("name")?.as_str()?.to_owned(),
        "named" | "user_defined" => data_type_name(&unnamed_type(data_type)?)?,
        "decimal" => with_arguments("NUMBER", &[number("precision"), number("scale")]),
        "int" | "big_int" | "small_int" | "tiny_int" => "INT".to_owned(),
        "float" | "double" => "FLOAT".to_owned(),
        "var_char" | "string" => with_arguments("VARCHAR", &[number("length")]),
        "binary" | "var_binary" => with_arguments("BINARY", &[number("length")]),
        "text" => "VARCHAR".to_owned(),
        "char" => with_arguments("CHAR", &[number("length")]),
        "boolean" => "BOOLEAN".to_owned(),
        "date" => "DATE".to_owned(),
        "time" if !zoned => with_arguments("TIME", &[number("precision")]),
        "timestamp" if zoned => with_arguments("TIMESTAMP_TZ", &[number("precision")]),
        "timestamp" => with_arguments("TIMESTAMP", &[number("precision")]),
        "array" => format!("ARRAY({})", data_type_name(object.get("element_type")?)?),
        "map" => format!(
            "MAP({}, {})",
            data_type_name(object.get("key_type")?)?,
            data_type_name(object.get("value_type")?)?
        ),
        "object" => format!(
            "OBJECT({})",
            field_names(object.get("fields")?.as_array()?)?.join(", ")
        ),
        _ => return None,
    })
}

/// Whether `node` is an OBJECT_CONSTRUCT call, which Snowflake types as OBJECT.
fn built_object(node: &Value) -> bool {
    node.get("function")
        .and_then(|function| function.get("name"))
        .and_then(Value::as_str)
        .is_some_and(|name| [OBJECT_CONSTRUCTOR, KEEP_NULL_CONSTRUCTOR].contains(&name))
}

/// A validated offset spelling keeps the clock digits a TIMESTAMPTZ instant cannot hold.
pub(crate) fn explicit_clock(
    mut operand: Emitted,
    clock: &ProjectedClock,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    let construct = node_construct("cast");
    let log = context.log;
    let target = SnowflakeType::TimestampTz { precision: 9 };
    let utc_offset = match clock {
        ProjectedClock::Literal(text) => {
            operand.literal = Some(Literal::Text(text.clone()));
            return zoned_text(&operand, target, false, (context, &construct))
                .map_err(|reason| outside_conditions(construct, reason));
        }
        ProjectedClock::Values { utc } => *utc,
    };
    let _rule = cast_rule(CAST_TEXT_TIMESTAMP, log);
    let text = operand.sql;
    let instant = marked(AUTO_INSTANT_ID, &[&text], &[], log)
        .map_err(|reason| outside_conditions(construct.clone(), reason))?;
    let sql = temporal_cast(
        &instant,
        (SnowflakeType::TimestampNtz { precision: 9 }, target),
        (context, &construct),
    )
    .map_err(|reason| outside_conditions(construct, reason))?;
    Ok(Emitted {
        utc_offset,
        literal_clock: Some(format!(
            "CAST(regexp_replace({text}, ' [+-][0-9:]+$', '') AS TIMESTAMP_NS)"
        )),
        clock_text: Some(text),
        ..Emitted::new(sql, target)
    })
}

/// Text to TIMESTAMP_TZ or _LTZ; a TIMESTAMP_TZ holds +00:00, raising for any other offset.
pub(crate) fn zoned_text(
    operand: &Emitted,
    to: SnowflakeType,
    trying: bool,
    (context, construct): (&Context<'_>, &Construct),
) -> Result<Emitted, String> {
    let log = context.log;
    let zoned = matches!(to, SnowflakeType::TimestampTz { .. });
    if let Some(Literal::Text(text)) = &operand.literal
        && let Some((utc, clock)) = zoned_literal_clock(text)
    {
        let _rule = cast_rule(CAST_TEXT_LITERAL, log);
        let sql = timestamp_literal(text, to, (context, construct))?;
        let literal_clock = match (to, clock) {
            (SnowflakeType::TimestampTz { precision }, Some(local)) => Some(timestamp_literal(
                local,
                SnowflakeType::TimestampNtz { precision },
                (context, construct),
            )?),
            _ => None,
        };
        return Ok(Emitted {
            utc_offset: zoned && utc,
            clock_text: literal_clock.as_ref().map(|_| operand.sql.clone()),
            literal_clock,
            ..Emitted::new(sql, to)
        });
    }
    let _rule = cast_rule(CAST_TEXT_TIMESTAMP, log);
    diverge(context, TIMESTAMP_RANGE, construct).map_err(|refusal| refusal.reason)?;
    diverge(context, DATE_TEXT_SPELLING, construct).map_err(|refusal| refusal.reason)?;
    let instant = match zoned {
        true => {
            diverge(context, TIMESTAMP_TZ_OFFSET, construct).map_err(|refusal| refusal.reason)?;
            marked(
                if trying {
                    TRY_AUTO_UTC_STAMP_ID
                } else {
                    AUTO_UTC_STAMP_ID
                },
                &[&operand.sql],
                &[],
                log,
            )?
        }
        false => marked(
            if trying {
                TRY_AUTO_INSTANT_ID
            } else {
                AUTO_INSTANT_ID
            },
            &[&operand.sql],
            &[],
            log,
        )?,
    };
    let sql = temporal_cast(
        &instant,
        (SnowflakeType::TimestampNtz { precision: 9 }, to),
        (context, construct),
    )?;
    Ok(Emitted {
        utc_offset: zoned,
        ..Emitted::new(sql, to)
    })
}
fn binary_cast(
    operand: Emitted,
    max_length: Option<u32>,
    trying: bool,
    (construct, site): (&Construct, Site<'_>),
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let rule = if operand.data_type == SnowflakeType::Binary {
        CAST_SAME_TYPE
    } else {
        CAST_PARSED_TEXT
    };
    let _rule = cast_rule(rule, log);
    let bytes = match operand.data_type {
        SnowflakeType::Binary if !trying => operand.sql,
        SnowflakeType::Varchar | SnowflakeType::Null => {
            let name = if trying { "TRY_TO_BINARY" } else { "TO_BINARY" };
            let digits = super::encodings::decode(name, &operand.sql, &[], (construct, site))?;
            format!("unhex({digits})")
        }
        other => {
            return Err(outside_conditions(
                construct.clone(),
                format!("binary cast of {other}"),
            ));
        }
    };
    let sql = match max_length {
        None => bytes,
        Some(n) => {
            let failure = if trying {
                "NULL".to_owned()
            } else {
                raised("binary value exceeds the declared byte length")
            };
            format!(
                "list_transform([{bytes}], lambda b: CASE WHEN octet_length(b) > {n} THEN CAST({failure} AS BLOB) ELSE b END)[1]"
            )
        }
    };
    Ok(Emitted::new(sql, SnowflakeType::Binary))
}
fn timestamp_text(
    operand: &Emitted,
    target: CastTarget,
    (context, construct): (&Context, &Construct),
) -> Result<String, String> {
    let log = context.log;
    let _rule = cast_rule(CAST_TO_TEXT, log);
    if let from @ SnowflakeType::TimestampTz { .. } = operand.data_type {
        let zone = operand
            .zone
            .as_ref()
            .ok_or_else(|| format!("casting {from} to VARCHAR has no proven conversion"))?;
        Ok(bounded(
            zoned_clock_text(&operand.sql, zone, false, log),
            target,
            log,
        ))
    } else if matches!(operand.data_type, SnowflakeType::TimestampLtz { .. }) {
        diverge(context, SESSION_TIMEZONE_UTC, construct).map_err(|refusal| refusal.reason)?;
        let wall = utc_wall_time(&operand.sql, log);
        let pattern = string_literal(&format!("{NTZ_OUTPUT_PATTERN} Z"), log);
        let unproven = raised("LTZ text requires a whole millisecond");
        Ok(bounded(
            format!(
                "list_transform([{wall}], lambda t: CASE WHEN epoch_us(t) % 1000 <> 0 THEN CAST({unproven} AS VARCHAR) ELSE strftime(t, {pattern}) END)[1]"
            ),
            target,
            log,
        ))
    } else {
        diverge(context, TIMESTAMP_TEXT_ROUNDING, construct).map_err(|refusal| refusal.reason)?;
        let unproven = raised(&format!(
            "{TIMESTAMP_TEXT_ROUNDING}: a timestamp whose dropped digits past the millisecond \
                 decide between truncating and rounding, which no recording shows"
        ));
        Ok(bounded(
            format!(
                "list_transform([{}], lambda ntz_text: CASE WHEN ((epoch_ns(ntz_text) % 1000000) \
                     + 1000000) % 1000000 >= 500000 THEN CAST({unproven} AS VARCHAR) \
                     ELSE strftime(ntz_text, {}) END)[1]",
                operand.sql,
                string_literal(NTZ_OUTPUT_PATTERN, log)
            ),
            target,
            log,
        ))
    }
}
/// Derive the offset from the instant, since a repeated local hour has two possible offsets.
pub(super) fn zoned_clock_text(
    sql: &str,
    zone: &str,
    formatted: bool,
    log: &ProvenanceLog,
) -> String {
    let (pattern, separator) = if formatted {
        ("%Y-%m-%d %H:%M:%S", ":")
    } else {
        (NTZ_OUTPUT_PATTERN, "")
    };
    let utc = utc_wall_time(sql, log);
    let wall = utc_to_zone(
        "z[1]",
        "z[2]",
        SnowflakeType::TimestampNtz {
            precision: MICROSECOND_DIGITS,
        },
        log,
    );
    let unproven =
        raised("Zoned timestamp text requires whole milliseconds and a whole-minute offset");
    format!(
        "list_transform([row({utc}, {zone})], lambda z: \
         list_transform([{wall}], lambda wall_clock: \
         list_transform([date_diff('second', z[1], wall_clock)], lambda delta: \
         CASE WHEN epoch_us(wall_clock) % 1000 <> 0 OR delta % 60 <> 0 THEN CAST({unproven} AS VARCHAR) \
         ELSE strftime(wall_clock, '{pattern}') || ' ' || CASE WHEN delta = 0 THEN 'Z' \
         ELSE printf('%s%02d{separator}%02d', IF(delta < 0, '-', '+'), abs(delta) // 3600, abs(delta) // 60 % 60) \
         END END)[1])[1])[1]"
    )
}

/// Explicit TZH:TZM uses a colon; the default timestamp format uses compact offsets.
pub(crate) fn written_clock(wall: &str, text: &str, formatted: Option<&ProvenanceLog>) -> Emitted {
    let sql = written_clock_text(wall, text, formatted.is_some());
    let site = formatted.and_then(|log| marked_as(OFFSET_TEXT_ID, (&[text], &[]), &sql, log));
    Emitted::new(site.unwrap_or(sql), SnowflakeType::Varchar)
}

fn scalar_target(
    to: &Value,
    construct: &Construct,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    if to
        .get("data_type")
        .and_then(Value::as_str)
        .is_some_and(|written| TEXT_TYPE_SPELLINGS.contains(&written))
    {
        log.equivalence(TEXT_TYPE_PAIR);
    }
    let type_name = data_type_name(to).ok_or_else(|| {
        missing(
            construct.clone(),
            "a cast target type has no name".to_owned(),
        )
    })?;
    if is_structured(to) {
        return Err(missing(
            construct.clone(),
            format!("casting to the structured type {type_name} {STRUCTURED_UNSUPPORTED}"),
        ));
    }
    Ok(type_name)
}
