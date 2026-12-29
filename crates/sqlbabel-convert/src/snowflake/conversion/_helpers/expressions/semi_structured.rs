//! VARIANT values held as DuckDB `JSON`: parsing, paths, inspection and casts.

use crate::snowflake::conversion::_helpers::support::steps::varchar_of_variant;
use crate::snowflake::conversion::constants::CHECK_JSON_NAME;
use crate::snowflake::conversion::constants::GET_NAME;
use crate::snowflake::conversion::constants::JSON_PATH_TEXT_NAME;
use serde_json::Value;
use sqlbabel_blocks::blocks::constants::INLINE_ARGUMENT_LIMIT;
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_blocks::blocks::main::varchar_length_check::varchar_length_check;
use sqlbabel_blocks::floats::constants::FLOAT_TEXT;
use sqlbabel_blocks::held::main::double_written::double_written;
use sqlbabel_blocks::held::main::variant_double::variant_double;
use sqlbabel_blocks::held::main::variant_json::variant_json;
use sqlbabel_blocks::held::main::variant_text::variant_text;
use sqlbabel_blocks::held::main::variant_type_name::variant_type_name;
use sqlbabel_blocks::held::main::variant_written::variant_written;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::semi_structured::constants::VARIANT_TYPED_VALUES;
use sqlbabel_blocks::semi_structured::constants::{JSON_FIDELITY, JSON_NULL, PATH_READ_KEYS};
use sqlbabel_blocks::semi_structured::main::json_get_computed::json_get_computed;
use sqlbabel_blocks::semi_structured::main::json_get_ignore_case::json_get_ignore_case;
use sqlbabel_blocks::semi_structured::main::json_guarded::json_guarded;
use sqlbabel_blocks::semi_structured::main::json_null_value::json_null_value;
use sqlbabel_blocks::semi_structured::main::json_path::json_path;
use sqlbabel_blocks::semi_structured::main::json_scalar::json_scalar;
use sqlbabel_blocks::semi_structured::main::json_serialized::json_serialized;
use sqlbabel_blocks::semi_structured::main::json_zoned_wall::json_zoned_wall;
use sqlbabel_blocks::semi_structured::models::{JsonCheck, JsonPath, PathStep, TypedSource};
use sqlbabel_blocks::text::main::json_check::json_check;
use sqlbabel_blocks::variants::main::json_kind_cast::json_kind_cast;
use sqlbabel_blocks::variants::main::json_type_name::json_type_name;
use sqlbabel_blocks::variants::main::json_typed_text::json_typed_text;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::failures::constants::{INVALID_EXTRACTION_PATH, INVALID_FIELD_PATH};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::schemas::models::{Holding, LeafKind};
use sqlbabel_semantics::snowflake::typing::models::{CastTarget, SnowflakeType};

use crate::snowflake::conversion::_helpers::expressions::held::read_json;
use crate::snowflake::conversion::_helpers::expressions::scalar::{
    convert_expression, convert_held,
};
use crate::snowflake::conversion::_helpers::expressions::temporal::temporal_cast;
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::builtin;
use crate::snowflake::conversion::_helpers::support::divergence::{allows, diverge};
use crate::snowflake::conversion::_helpers::support::scope::{
    Context, Emitted, Literal, VariantRoot,
};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    LITERAL_NUMBER, LITERAL_STRING, field, node_construct, node_kind, payload_object,
    require_understood,
};
use crate::snowflake::conversion::constants::{
    GET_PATH_NAME, KEEP_NULL_CONSTRUCTOR, LITERAL_KIND, NEGATE_KIND, OBJECT_CONSTRUCT_RULE,
    PARSE_JSON_RULE, PARSE_JSON_VARIANT, SUBSCRIPT_PAIR, TRY_PARSE_JSON_NAME, VARIANT_CAST,
    VARIANT_COMPUTED_GET, VARIANT_HELD_UNREAD, VARIANT_INSPECT, VARIANT_NAME, VARIANT_PATH,
    VARIANT_TYPE_NAME,
};
use crate::snowflake::conversion::constants::{
    IS_INTEGER_NAME, KIND_CAST_TARGETS, VARIANT_KIND_CAST, VARIANT_KIND_RULE,
};
use sqlbabel_policy::policy::constants::{DATE_TEXT_SPELLING, TIMESTAMP_RANGE};

/// The lambda parameter a long VARIANT is bound to while its kind is checked.
const HELD_KIND: &str = "held_kind";

/// Parse text, or check only the presence of a diagnostic for CHECK_JSON under a null test.
pub(crate) fn parse_json(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(PARSE_JSON_RULE);
    let (text, last_wins) = match arguments {
        [text] => (text, false),
        [text, mode]
            if construct.name != CHECK_JSON_NAME
                && matches!(convert_expression(mode, site)?.literal, Some(Literal::Text(s)) if s == "d") =>
        {
            (text, true)
        }
        _ => {
            return Err(outside_conditions(
                construct.clone(),
                "expected JSON text with an optional literal 'd'".to_owned(),
            ));
        }
    };
    if !last_wins
        && matches!(construct.name.as_str(), "PARSE_JSON")
        && let Some(sql) = super::project_functions::message_object(text, false, site)?
    {
        return Ok(semi_structured(sql));
    }
    let operand = convert_expression(text, site)?;
    let text = match operand.data_type {
        SnowflakeType::Varchar | SnowflakeType::Null => operand.sql,
        SnowflakeType::SemiStructured => {
            let _variant = site.context.log.rule(PARSE_JSON_VARIANT);
            varchar_of_variant(&operand.sql, construct, site.context.log)?
        }
        other => {
            return Err(outside_conditions(
                construct.clone(),
                format!("a {other} operand needs an implicit conversion to text"),
            ));
        }
    };
    diverge(site.context, JSON_FIDELITY, construct)?;
    if construct.name == CHECK_JSON_NAME {
        let parsed = json_guarded("src", true, JsonCheck::Snowflake(None), site.context.log);
        return Ok(Emitted::new(
            json_check(&text, &parsed),
            SnowflakeType::Boolean,
        ));
    }
    let trying = construct.name == TRY_PARSE_JSON_NAME;
    if last_wins {
        let member = r#""[a-zA-Z0-9_]+"\s*:\s*(true|false|null|-?[0-9]{1,15}|"[^"\\]*")"#;
        let guarded = json_guarded("src", trying, JsonCheck::Snowflake(None), site.context.log);
        return Ok(semi_structured(format!(
            r#"list_transform([{text}], lambda src: CASE WHEN json_valid(src) AND
            regexp_full_match(src, '\s*\{{\s*({member}\s*,\s*)*{member}\s*\}}\s*')
            THEN list_transform([row(list_reverse(json_keys(src)), list_reverse(json_extract(src, '$.*')))], lambda pairs:
            to_json(map_from_entries(list_transform(list_sort(list_distinct(pairs[1])), lambda k:
            row(k, pairs[2][list_position(pairs[1], k)])))))[1] ELSE {guarded} END)[1]"#
        )));
    }
    Ok(semi_structured(json_guarded(
        &text,
        trying,
        JsonCheck::Snowflake(None),
        site.context.log,
    )))
}

/// TO_OBJECT parses a string inside the VARIANT before checking its kind.
pub(crate) fn to_object(
    value: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(VARIANT_KIND_CAST);
    let Some(args) = super::temporal_functions::builtin(value, "PARSE_JSON", site) else {
        return Err(outside_conditions(
            construct.clone(),
            "expected PARSE_JSON".to_owned(),
        ));
    };
    let parse = super::super::support::tree::function_construct("PARSE_JSON");
    let json = parse_json(args, &parse, site)?.sql;
    let parsed = json_guarded(
        "json_extract_string(v, '$')",
        false,
        JsonCheck::Snowflake(None),
        log,
    );
    let object = format!(
        "list_transform([{json}], lambda v: CASE WHEN json_type(v) = 'VARCHAR' THEN {parsed} ELSE v END)[1]"
    );
    Ok(semi_structured(json_kind_cast(&object, "OBJECT", log)))
}

/// A VARIANT base column guarded as PARSE_JSON's result is; `reads` lists its literal paths read.
pub(crate) fn guarded_column(
    sql: &str,
    reads: Option<&[Vec<PathStep>]>,
    context: &Context<'_>,
) -> Result<String, Refusal> {
    diverge(context, JSON_FIDELITY, &node_construct("column"))?;
    Ok(json_guarded(
        sql,
        false,
        JsonCheck::Snowflake(reads),
        context.log,
    ))
}

/// `v:a.b[0]`: a literal path into a VARIANT.
pub(crate) fn variant_path(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("j_s_o_n_extract");
    let _rule = site.context.log.rule(VARIANT_PATH);
    let payload = payload_object(payload, &construct)?;
    require_understood(
        payload,
        &["this", "expression", "variant_extract"],
        &construct,
    )?;
    let source = field(payload, "this", &construct)?;
    let path = field(payload, "expression", &construct)?;
    let text = path
        .get("literal")
        .and_then(|literal| literal.get("value"))
        .and_then(Value::as_str)
        .ok_or_else(|| {
            outside_conditions(construct.clone(), "a path other than a literal".to_owned())
        })?;
    if let Some(result) =
        super::structured::read(source, super::structured::Read::Field(text), site)
    {
        return result;
    }
    let base = variant_operand(source, &construct, site)?;
    let steps = path_steps(text).ok_or_else(|| {
        outside_conditions(
            construct.clone(),
            format!("the path `{text}` is not plain keys and indexes"),
        )
    })?;
    located(&base, &steps, &construct, site.context)
}

/// `v[0]` or `v['key']` on a VARIANT.
pub(crate) fn variant_subscript(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("subscript");
    let _rule = site.context.log.rule(VARIANT_PATH);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["this", "index"], &construct)?;
    let source = field(payload, "this", &construct)?;
    let index = field(payload, "index", &construct)?;
    if let Some(result) =
        super::structured::read(source, super::structured::Read::Index(index), site)
    {
        return result;
    }
    let base = variant_operand(source, &construct, site)?;
    let key = convert_expression(index, site)?;
    match step_of(&key, &construct) {
        Ok(step) => located(&base, &[step], &construct, site.context),
        Err(refusal) if negative_literal(index) => Err(refusal),
        Err(refusal) => {
            let got = computed_get((base, key), refusal, site)?;
            site.context.log.equivalence(SUBSCRIPT_PAIR);
            Ok(got)
        }
    }
}

/// GET, GET_PATH and GET_IGNORE_CASE with literal or computed keys, indexes and paths.
pub(crate) fn variant_get(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(VARIANT_PATH);
    let [value, key] = arguments else {
        return Err(outside_conditions(
            construct.clone(),
            format!("{name} takes two arguments"),
        ));
    };
    if name == GET_NAME
        && super::temporal_functions::builtin(value, "MAP_CONSTRUCT", site).is_some()
    {
        return super::maps::read(name, arguments, construct, site);
    }
    if name == JSON_PATH_TEXT_NAME {
        let log = site.context.log;
        let parse = super::super::support::tree::function_construct("PARSE_JSON");
        let base = parse_json(std::slice::from_ref(value), &parse, site)?;
        let path = convert_expression(key, site)?;
        if !matches!(path.data_type, SnowflakeType::Varchar | SnowflakeType::Null) {
            return Err(outside_conditions(
                construct.clone(),
                "expected a text path".to_owned(),
            ));
        }
        let extracted = json_path(&base.sql, JsonPath::Computed(&path.sql), log)
            .map_err(|reason| outside_conditions(construct.clone(), reason))?;
        return Ok(Emitted::new(
            varchar_of_variant(&extracted, construct, log)?,
            SnowflakeType::Varchar,
        ));
    }
    let base = variant_operand(value, construct, site)?;
    match name {
        "GET" if invalid_index(key) => {
            let error = raised(&tagged_message(
                INVALID_EXTRACTION_PATH,
                "GET index outside 0 through 2147483647",
            ));
            Ok(semi_structured(format!("CAST({error} AS JSON)")))
        }
        "GET" if negative_literal(key) => Err(outside_conditions(
            construct.clone(),
            "GET at a negative constant index, which Snowflake rejects".to_owned(),
        )),
        "GET" => {
            let key = convert_expression(key, site)?;
            if key.data_type == SnowflakeType::Null {
                return Ok(semi_structured(variant_null(site.context.log)));
            }
            if let Some(Literal::Text(text)) = &key.literal
                && (PATH_READ_KEYS.contains(&text.as_str()) || text.contains(['"', '\\']))
            {
                let sql = json_get_computed(
                    &read_json(&base, site.context),
                    (&key.sql, false),
                    site.context.log,
                );
                return Ok(extracted(&base, sql));
            }
            match step_of(&key, construct) {
                Ok(step) => located(&base, &[step], construct, site.context),
                Err(refusal) => computed_get((base, key), refusal, site),
            }
        }
        _ => {
            let key = convert_expression(key, site)?;
            let text = match &key.literal {
                Some(Literal::Number(digits))
                    if name == GET_PATH_NAME && digits.bytes().all(|b| b.is_ascii_digit()) =>
                {
                    let error = raised(&tagged_message(
                        INVALID_FIELD_PATH,
                        &format!("Bad compound object's field path name '{digits}' in GET_PATH"),
                    ));
                    let json = read_json(&base, site.context);
                    return Ok(semi_structured(format!(
                        "CASE WHEN {json} IS NULL THEN NULL ELSE CAST({error} AS JSON) END"
                    )));
                }
                Some(Literal::Number(digits)) if digits.bytes().all(|b| b.is_ascii_digit()) => {
                    let trimmed = digits.trim_start_matches('0');
                    Some(if trimmed.is_empty() { "0" } else { trimmed })
                }
                Some(Literal::Text(text)) => Some(text.as_str()),
                None if key.data_type == SnowflakeType::Varchar => None,
                _ => {
                    return Err(outside_conditions(
                        construct.clone(),
                        format!("{name} requires a text key"),
                    ));
                }
            };
            if name == GET_PATH_NAME
                && let Some(text) = text
            {
                let steps = path_steps(text).ok_or_else(|| {
                    outside_conditions(construct.clone(), format!("the path `{text}` is not plain"))
                })?;
                return located(&base, &steps, construct, site.context);
            }
            diverge(site.context, JSON_FIDELITY, construct)?;
            if name == GET_PATH_NAME {
                let base = json_only(base, construct)?;
                return json_path(&base, JsonPath::Computed(&key.sql), site.context.log)
                    .map(semi_structured)
                    .map_err(|reason| outside_conditions(construct.clone(), reason));
            }
            json_get_ignore_case(
                &read_json(&base, site.context),
                (&key.sql, text),
                site.context.log,
            )
            .map(|sql| extracted(&base, sql))
            .map_err(|reason| outside_conditions(construct.clone(), reason))
        }
    }
}

/// GET of `base` at a key or index `step` computed per row; `refusal` when it is another literal.
fn computed_get(
    (base, step): (Emitted, Emitted),
    refusal: Refusal,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if step.literal.is_some() {
        return Err(refusal);
    }
    let index = match step.data_type {
        SnowflakeType::Number { scale: 0, .. } => true,
        SnowflakeType::Varchar => false,
        _ => return Err(refusal),
    };
    let _computed = site.context.log.rule(VARIANT_COMPUTED_GET);
    let sql = json_get_computed(
        &read_json(&base, site.context),
        (&step.sql, index),
        site.context.log,
    );
    Ok(extracted(&base, sql))
}

/// Only literal indexes have a fixed upper bound. Per-row indexes can exceed 64 bits.
fn invalid_index(node: &Value) -> bool {
    let negative = negative_literal(node);
    let index = if negative {
        &node[NEGATE_KIND]["this"]
    } else {
        node
    };
    let literal = &index[LITERAL_KIND];
    literal["literal_type"] == LITERAL_NUMBER
        && literal["value"].as_str().is_some_and(|digits| {
            digits.bytes().all(|byte| byte.is_ascii_digit())
                && digits
                    .parse::<u128>()
                    .is_ok_and(|number| number > i32::MAX as u128 || (negative && number != 0))
        })
}

/// Whether `node` is a negated number literal, a constant Snowflake checks when it compiles.
fn negative_literal(node: &Value) -> bool {
    match node_kind(node) {
        Some((NEGATE_KIND, payload)) => payload
            .get("this")
            .and_then(node_kind)
            .is_some_and(|(kind, _)| kind == LITERAL_KIND),
        _ => false,
    }
}

/// TYPEOF, IS_NULL_VALUE, STRIP_NULL_VALUE and TO_JSON of a VARIANT.
pub(crate) fn variant_inspect(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let [value] = arguments else {
        return Err(outside_conditions(
            construct.clone(),
            format!("{name} takes one argument"),
        ));
    };
    if matches!(name, "IS_NULL_VALUE")
        && let Some([object, key]) = builtin(value, GET_NAME, site)
        && let Some([written, column]) = builtin(object, KEEP_NULL_CONSTRUCTOR, site)
        && key == written
        && key["literal"]["literal_type"] == LITERAL_STRING
        && column.get("column").is_some()
        && let operand = convert_expression(column, site)?
        && matches!(operand.data_type, SnowflakeType::TimestampTz { .. })
    {
        let _inspect = log.rule(VARIANT_INSPECT);
        let _path = log.rule(VARIANT_PATH);
        let _object = log.rule(OBJECT_CONSTRUCT_RULE);
        return Ok(Emitted::new(
            format!("({} IS NULL)", operand.sql),
            SnowflakeType::Boolean,
        ));
    }
    let base = variant_operand(value, construct, site)?;
    let held = base.is_variant_held();
    match name {
        "TYPEOF" => {
            let _rule = log.rule(VARIANT_TYPE_NAME);
            if base.held == Holding::Xml {
                return Ok(Emitted::new(
                    format!(
                        "CASE WHEN json_type({}) = 'OBJECT' THEN 'XML' ELSE {} END",
                        base.sql,
                        json_type_name(&base.sql, false, log)
                    ),
                    SnowflakeType::Varchar,
                ));
            }
            site.context
                .typed
                .inspect((base.data_type, base.untainted), construct);
            let typed = allows(site.context, VARIANT_TYPED_VALUES, construct);
            let typed_name = match base.leaf_kind {
                Some(LeafKind::Date) => Some("DATE"),
                Some(LeafKind::Timestamp) => Some("TIMESTAMP_NTZ"),
                Some(LeafKind::TimestampLocal) => Some("TIMESTAMP_LTZ"),
                Some(LeafKind::FloatContainer | LeafKind::XmlFields) | None => None,
            };
            if !held && let Some(name) = typed_name {
                let kind = json_type_name(&base.sql, false, log);
                return Ok(Emitted::new(
                    format!("replace({kind}, 'VARCHAR', '{name}')"),
                    SnowflakeType::Varchar,
                ));
            }
            let sql = match held {
                true => variant_type_name(&base.sql, typed, log),
                false => json_type_name(&base.sql, typed, log),
            };
            Ok(Emitted::new(sql, SnowflakeType::Varchar))
        }
        "IS_DECIMAL" | "IS_INTEGER" => {
            let _rule = log.rule(VARIANT_KIND_RULE);
            if held {
                return Err(outside_conditions(
                    construct.clone(),
                    format!("{name} of a value DuckDB holds apart from JSON, such as a FLOAT"),
                ));
            }
            let types = if name == IS_INTEGER_NAME {
                site.context
                    .typed
                    .inspect((base.data_type, base.untainted), construct);
                "('INTEGER')"
            } else {
                "('INTEGER', 'DECIMAL')"
            };
            Ok(Emitted::new(
                format!("({} IN {types})", json_type_name(&base.sql, false, log)),
                SnowflakeType::Boolean,
            ))
        }
        "IS_NULL_VALUE" => {
            let _rule = log.rule(VARIANT_INSPECT);
            Ok(Emitted::new(
                json_null_value(&read_json(&base, site.context), log),
                SnowflakeType::Boolean,
            ))
        }
        "STRIP_NULL_VALUE" => {
            let _rule = log.rule(VARIANT_INSPECT);
            let sql = format!(
                "(CASE WHEN {} THEN NULL ELSE {} END)",
                json_null_value(&read_json(&base, site.context), log),
                base.sql
            );
            Ok(Emitted {
                sql,
                literal: None,
                not_null: false,
                ..base
            })
        }
        _ => {
            let _rule = log.rule(VARIANT_INSPECT);
            diverge(site.context, JSON_FIDELITY, construct)?;
            let sql = match held {
                false if base.held == Holding::Xml => {
                    let name = crate::snowflake::conversion::constants::XML_JSON;
                    super::xml::xml_handler(name, construct, site.context)?;
                    format!("\"{name}\"(CAST({} AS VARCHAR))", base.sql)
                }
                true if base.root == VariantRoot::Double => double_written(&base.sql, log),
                true => variant_written(&base.sql, log),
                false => json_serialized(&rendered_json(&base, log), log),
            };
            Ok(Emitted::new(sql, SnowflakeType::Varchar))
        }
    }
}

/// Only a terminal text read may drop submillisecond digits from a boxed timestamp.
pub(crate) fn rendered_json(operand: &Emitted, log: &ProvenanceLog) -> String {
    match (&operand.temporal_scalar, operand.leaf_kind) {
        (Some(sql), Some(LeafKind::Timestamp)) => json_typed_text(sql, TypedSource::Millis, log),
        _ => operand.sql.clone(),
    }
}

/// A VARIANT cast to VARIANT unchanged, or to a scalar type; objects and arrays raise.
pub(crate) fn variant_cast(
    operand: &Emitted,
    (type_name, target): (&str, CastTarget),
    trying: bool,
    (context, construct): (&Context<'_>, &Construct),
) -> Result<String, String> {
    let _rule = context.log.rule(VARIANT_CAST);
    if trying {
        return Err("TRY_CAST of a VARIANT has no proven conversion".to_owned());
    }
    if type_name == VARIANT_NAME {
        return Ok(operand.sql.clone());
    }
    diverge(context, JSON_FIDELITY, construct).map_err(|refusal| refusal.reason)?;
    if matches!(target.data_type, SnowflakeType::TimestampNtz { .. }) {
        diverge(context, TIMESTAMP_RANGE, construct).map_err(|refusal| refusal.reason)?;
        if operand.leaf_kind == Some(LeafKind::Timestamp)
            && let Some(sql) = &operand.temporal_scalar
        {
            match target.data_type {
                SnowflakeType::TimestampNtz { precision: 9 } => {
                    return cast(sql, target.data_type, context.log);
                }
                SnowflakeType::TimestampNtz { precision: 0 } => {
                    return cast(
                        &format!("strftime({sql}, '%Y-%m-%d %H:%M:%S')"),
                        target.data_type,
                        context.log,
                    );
                }
                _ => (),
            }
        }
    }
    match (target.data_type, target.max_length) {
        (SnowflakeType::TimestampTz { precision: 9 }, _) => {
            diverge(context, DATE_TEXT_SPELLING, construct).map_err(|refusal| refusal.reason)?;
            diverge(context, TIMESTAMP_RANGE, construct).map_err(|refusal| refusal.reason)?;
            temporal_cast(
                &json_zoned_wall(&operand.sql, context.log),
                (
                    SnowflakeType::TimestampNtz { precision: 9 },
                    target.data_type,
                ),
                (context, construct),
            )
        }
        (SnowflakeType::Varchar, max_length) => {
            let mut text =
                varchar_of_variant(&rendered_json(operand, context.log), construct, context.log)
                    .map_err(|refusal| refusal.reason)?;
            if operand.held == Holding::Xml {
                let name = crate::snowflake::conversion::constants::XML_TEXT;
                super::xml::xml_handler(name, construct, context).map_err(|e| e.reason)?;
                text = format!(
                    "CASE WHEN json_type({0}) = 'OBJECT' THEN \"{name}\"(CAST({0} AS VARCHAR)) ELSE {text} END",
                    operand.sql
                );
            }
            Ok(match max_length {
                Some(limit) => varchar_length_check(&text, limit, context.log),
                None => text,
            })
        }
        (to, _) => json_scalar(&operand.sql, to, context.log),
    }
}

/// A cast of a VARIANT-held value: to VARIANT unchanged, to text or DATE through JSON, or FLOAT.
pub(crate) fn held_cast(
    operand: Emitted,
    (type_name, target): (&str, CastTarget),
    trying: bool,
    (context, construct): (&Context<'_>, &Construct),
) -> Result<Emitted, Refusal> {
    let log = context.log;
    let _rule = log.rule(VARIANT_CAST);
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    if trying {
        return Err(refuse("TRY_CAST of a VARIANT has no proven conversion"));
    }
    if type_name == VARIANT_NAME {
        return Ok(operand);
    }
    if let Some((_, kind)) = KIND_CAST_TARGETS
        .iter()
        .find(|(name, _)| *name == type_name)
    {
        let _kind = log.rule(VARIANT_KIND_CAST);
        let checked = |held: &str| {
            let checked = json_kind_cast(&variant_json(held, log), kind, log);
            format!("(CASE WHEN {checked} IS NULL THEN NULL ELSE {held} END)")
        };
        let sql = match operand.sql.len() > INLINE_ARGUMENT_LIMIT {
            true => format!(
                "list_transform([{}], lambda {HELD_KIND}: {})[1]",
                operand.sql,
                checked(HELD_KIND)
            ),
            false => checked(&operand.sql),
        };
        return Ok(Emitted { sql, ..operand });
    }
    let sql = match (target.data_type, target.max_length) {
        (SnowflakeType::Varchar, max_length) => {
            diverge(context, JSON_FIDELITY, construct)?;
            let element = matches!(operand.root, VariantRoot::Element { .. });
            if !element && operand.root != VariantRoot::Container {
                diverge(context, FLOAT_TEXT, construct)?;
            }
            let text = variant_text(&operand.sql, element, log);
            match max_length {
                Some(max_length) => varchar_length_check(&text, max_length, log),
                None => text,
            }
        }
        (SnowflakeType::Float, _) => {
            diverge(context, JSON_FIDELITY, construct)?;
            variant_double(&operand.sql, log)
        }
        (
            to @ (SnowflakeType::Date
            | SnowflakeType::Boolean
            | SnowflakeType::Number { scale: 0, .. }),
            _,
        ) => {
            diverge(context, JSON_FIDELITY, construct)?;
            json_scalar(&variant_json(&operand.sql, log), to, log)
                .map_err(|reason| refuse(&reason))?
        }
        (other, _) => {
            return Err(refuse(&format!(
                "a cast of a VARIANT built from a FLOAT to {other}, which no recording shows"
            )));
        }
    };
    Ok(Emitted::new(sql, target.data_type))
}

/// SQL NULL as a VARIANT.
pub(crate) fn variant_null(log: &ProvenanceLog) -> String {
    log.building_block(JSON_NULL);
    "CAST(NULL AS JSON)".to_owned()
}

fn semi_structured(sql: String) -> Emitted {
    Emitted::new(sql, SnowflakeType::SemiStructured)
}

fn variant_operand(
    node: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let emitted = convert_held(node, site)?;
    match emitted.data_type {
        SnowflakeType::SemiStructured => Ok(emitted),
        other => Err(outside_conditions(
            construct.clone(),
            format!("a path into a {other} value, not a VARIANT"),
        )),
    }
}

/// A literal path into a VARIANT, into a held one through its JSON.
fn located(
    base: &Emitted,
    steps: &[PathStep],
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    let sql = json_path(
        &read_json(base, context),
        JsonPath::Steps(steps),
        context.log,
    )
    .map_err(|reason| outside_conditions(construct.clone(), reason))?;
    Ok(extracted(base, sql))
}

/// Both literal and computed paths can select a typed FLOAT from a held container.
fn extracted(base: &Emitted, sql: String) -> Emitted {
    match base.is_variant_held() {
        true => Emitted::variant_held(
            sql,
            VariantRoot::Element {
                double: base.leaf_kind == Some(LeafKind::FloatContainer),
            },
        ),
        false if base.held == Holding::Xml || base.leaf_kind == Some(LeafKind::XmlFields) => {
            Emitted {
                held: Holding::Xml,
                untainted: true,
                ..semi_structured(sql)
            }
        }
        false => Emitted {
            leaf_kind: base.leaf_kind,
            ..semi_structured(sql)
        },
    }
}

/// The JSON operand of a reader that has no rule for VARIANT-held values.
fn json_only(base: Emitted, construct: &Construct) -> Result<String, Refusal> {
    match base.is_variant_held() {
        true => Err(outside_conditions(
            construct.clone(),
            VARIANT_HELD_UNREAD.to_owned(),
        )),
        false => Ok(base.sql),
    }
}

/// The path step a converted key or index literal names.
fn step_of(key: &Emitted, construct: &Construct) -> Result<PathStep, Refusal> {
    match key.literal.clone() {
        Some(Literal::Text(key)) if PATH_READ_KEYS.contains(&key.as_str()) => {
            Err(outside_conditions(
                construct.clone(),
                format!("the key `{key}`, which a quoted JSON path cannot name"),
            ))
        }
        Some(Literal::Text(key)) => Ok(PathStep::Key(key)),
        Some(Literal::Number(digits)) => digits.parse().map(PathStep::Index).map_err(|_| {
            outside_conditions(
                construct.clone(),
                format!("the index {digits} is not a whole number"),
            )
        }),
        _ => Err(outside_conditions(
            construct.clone(),
            "a key or index other than a literal".to_owned(),
        )),
    }
}

/// The steps of a Snowflake path: dotted keys, `[n]` indexes and `["key"]` keys.
pub(crate) fn path_steps(text: &str) -> Option<Vec<PathStep>> {
    let mut steps: Vec<PathStep> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(bracketed) = rest.strip_prefix("[\"") {
            let end = bracketed.find("\"]")?;
            steps.push(PathStep::Key(bracketed[..end].to_owned()));
            rest = &bracketed[end + 2..];
        } else if let Some(bracketed) = rest.strip_prefix('[') {
            let end = bracketed.find(']')?;
            let digits = &bracketed[..end];
            if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            let index = match digits.parse() {
                Ok(index) => index,
                Err(_) => return None,
            };
            steps.push(PathStep::Index(index));
            rest = &bracketed[end + 1..];
        } else {
            let key_text = match rest.strip_prefix('.') {
                Some(after) if !steps.is_empty() => after,
                Some(_) => return None,
                None if steps.is_empty() => rest,
                None => return None,
            };
            let end = key_text.find(['.', '[']).unwrap_or(key_text.len());
            let key = &key_text[..end];
            if key.is_empty() || key.contains(['"', ']', '*']) {
                return None;
            }
            steps.push(PathStep::Key(key.to_owned()));
            rest = &key_text[end..];
        }
    }
    (!steps.is_empty()).then_some(steps)
}
