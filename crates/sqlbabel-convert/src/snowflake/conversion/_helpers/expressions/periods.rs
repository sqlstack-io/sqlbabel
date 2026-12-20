//! Keep period pairs internal until an explicit scalar reader consumes them.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::failures::constants::{INVALID_PERIOD, INVALID_PERIOD_TEXT};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::scalar::{call_name, convert_expression};
use crate::snowflake::conversion::_helpers::expressions::temporal::literal_date;
use crate::snowflake::conversion::_helpers::support::scope::{Emitted, Literal};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    field, function_construct, list, node_construct, node_kind, payload_object, require_understood,
};
use crate::snowflake::conversion::constants::{
    PERIOD_BEGIN, PERIOD_CONSTRUCT, PERIOD_CONTAINS, PERIOD_RULE,
};

/// Fixed-width ISO date bounds sort in the same order as their typed pair.
pub(super) fn period_text(node: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
    let Some((input, target)) = super::structured::plain_cast(node) else {
        return Ok(None);
    };
    let Some(name) = super::casts::data_type_name(target) else {
        return Ok(None);
    };
    let (bound, width, ty, rendered) = match name.to_ascii_uppercase().as_str() {
        "PERIOD ( DATE )" | "PERIOD(DATE)" => ("[0-9]{4}-[0-9]{2}-[0-9]{2}", 10, "DATE", "s"),
        "PERIOD ( TIMESTAMP_NTZ )" | "PERIOD(TIMESTAMP_NTZ)" => (
            "[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2}",
            19,
            "TIMESTAMP",
            "'[' || substr(s,2,19) || '.000, ' || substr(s,23,19) || '.000)'",
        ),
        _ => return Ok(None),
    };
    let _rule = site.context.log.rule(PERIOD_RULE);
    let value = convert_expression(input, site)?;
    if !matches!(
        value.data_type,
        SnowflakeType::Varchar | SnowflakeType::Null
    ) {
        return Ok(None);
    }
    let invalid = raised(&tagged_message(
        INVALID_PERIOD_TEXT,
        "PERIOD begin must be strictly less than end",
    ));
    let unsupported = raised("Expected canonical half-open PERIOD text");
    let second = width + 4;
    Ok(Some(format!(
        "list_transform([({})::VARCHAR], lambda s: CASE WHEN s IS NULL THEN NULL \
         WHEN NOT regexp_full_match(s, '[[]{bound}, {bound}[)]') THEN {unsupported} \
         WHEN substr(s,2,{width})::{ty} >= substr(s,{second},{width})::{ty} THEN {invalid} \
         ELSE {rendered} END)[1]",
        value.sql
    )))
}

/// Bind both inputs once, including the checks on both ends of each period.
fn pair(left: &str, right: &str, expression: &str) -> String {
    format!(
        "list_transform([struct_pack(l := {left}, r := {right})], lambda p: CASE WHEN p['l'] IS NULL OR p['r'] IS NULL THEN NULL ELSE {expression} END)[1]"
    )
}

/// Return the private pair and its endpoint type, or None for a scalar operand.
fn period(node: &Value, site: Site<'_>) -> Result<Option<(String, SnowflakeType)>, Refusal> {
    if let Some(("cast", payload)) = node_kind(node)
        && matches!(
            payload.pointer("/to/data_type").and_then(Value::as_str),
            Some("custom")
        )
        && matches!(
            payload.pointer("/to/name").and_then(Value::as_str),
            Some("PERIOD ( DATE )")
        )
    {
        let construct = node_construct("cast");
        let payload = payload_object(payload, &construct)?;
        require_understood(payload, &["this", "to"], &construct)?;
        let operand = convert_expression(field(payload, "this", &construct)?, site)?;
        if let Some(Literal::Text(text)) = operand.literal
            && let Some(bounds) = text.strip_prefix('[').and_then(|s| s.strip_suffix(')'))
            && let Some((begin, end)) = bounds.split_once(", ")
            && literal_date(begin) == Some(begin)
            && literal_date(end) == Some(end)
            && begin < end
        {
            return Ok(Some((
                format!("struct_pack(b := DATE '{begin}', e := DATE '{end}')"),
                SnowflakeType::Date,
            )));
        }
        return Err(outside_conditions(
            construct,
            "expected a half-open period of two ordered ISO dates".to_owned(),
        ));
    }
    let Some(("function", payload)) = node_kind(node) else {
        return Ok(None);
    };
    let name = call_name(payload);
    if !matches!(
        name.as_str(),
        PERIOD_CONSTRUCT | "PERIOD_INTERSECT" | "PERIOD_LDIFF" | "PERIOD_RDIFF"
    ) || site.context.schema.functions.contains_key(&name)
        || site.context.options.overrides.contains_key(&name)
    {
        return Ok(None);
    }
    let construct = function_construct(&name);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["name", "args"], &construct)?;
    let invalid = || {
        outside_conditions(
            construct.clone(),
            "expected two like period operands or endpoints".to_owned(),
        )
    };
    let [left, right] = list(payload, "args") else {
        return Err(invalid());
    };
    if name == PERIOD_CONSTRUCT {
        let begin = convert_expression(left, site)?;
        let end = convert_expression(right, site)?;
        if begin.data_type != end.data_type
            || !matches!(
                begin.data_type,
                SnowflakeType::Date | SnowflakeType::TimestampNtz { .. }
            )
        {
            return Err(invalid());
        }
        let error = raised(&tagged_message(
            INVALID_PERIOD,
            "PERIOD begin must be strictly less than end",
        ));
        let sql = pair(
            &begin.sql,
            &end.sql,
            &format!(
                "CASE WHEN p['l'] < p['r'] THEN struct_pack(b := p['l'], e := p['r']) ELSE {error} END"
            ),
        );
        return Ok(Some((sql, begin.data_type)));
    }
    let (l, ty) = period(left, site)?.ok_or_else(invalid)?;
    let (r, other) = period(right, site)?.ok_or_else(invalid)?;
    if ty != other {
        return Err(invalid());
    }
    let expression = match name.as_str() {
        "PERIOD_LDIFF" => {
            "CASE WHEN p['l']['b'] < p['r']['b'] AND p['r']['b'] < p['l']['e'] THEN struct_pack(b := p['l']['b'], e := p['r']['b']) END"
        }
        "PERIOD_RDIFF" => {
            "CASE WHEN p['l']['b'] < p['r']['e'] AND p['r']['e'] < p['l']['e'] THEN struct_pack(b := p['r']['e'], e := p['l']['e']) END"
        }
        _ => {
            "CASE WHEN p['l']['b'] < p['r']['e'] AND p['r']['b'] < p['l']['e'] THEN struct_pack(b := greatest(p['l']['b'],p['r']['b']), e := least(p['l']['e'],p['r']['e'])) END"
        }
    };
    Ok(Some((pair(&l, &r, expression), ty)))
}

pub(crate) fn period_call(
    name: &str,
    args: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(PERIOD_RULE);
    let invalid = || {
        outside_conditions(
            construct.clone(),
            "expected periods with matching endpoint types".to_owned(),
        )
    };
    let (left, ty) = period(&args[0], site)?.ok_or_else(invalid)?;
    let Some(second) = args.get(1) else {
        let field = if name == PERIOD_BEGIN { "b" } else { "e" };
        return Ok(Emitted::new(format!("({left})['{field}']"), ty));
    };
    let (right, other, expression) = if let Some((right, other)) = period(second, site)? {
        let expression = match name {
            PERIOD_CONTAINS => "p['l']['b'] <= p['r']['b'] AND p['r']['e'] <= p['l']['e']",
            "PERIOD_EQUALS" => "p['l'] = p['r']",
            "PERIOD_MEETS" => "p['l']['e'] = p['r']['b'] OR p['r']['e'] = p['l']['b']",
            "PERIOD_OVERLAPS" => "p['l']['b'] < p['r']['e'] AND p['r']['b'] < p['l']['e']",
            "PERIOD_PRECEDES" => "p['l']['e'] <= p['r']['b']",
            "PERIOD_SUCCEEDS" => "p['r']['e'] <= p['l']['b']",
            "PERIOD_IMMEDIATELY_PRECEDES" => "p['l']['e'] = p['r']['b']",
            "PERIOD_IMMEDIATELY_SUCCEEDS" => "p['r']['e'] = p['l']['b']",
            _ => return Err(invalid()),
        };
        (right, other, expression)
    } else if name == PERIOD_CONTAINS {
        let instant = convert_expression(second, site)?;
        (
            instant.sql,
            instant.data_type,
            "p['l']['b'] <= p['r'] AND p['r'] < p['l']['e']",
        )
    } else {
        return Err(invalid());
    };
    if ty != other {
        return Err(invalid());
    }
    Ok(Emitted::new(
        pair(&left, &right, expression),
        SnowflakeType::Boolean,
    ))
}
