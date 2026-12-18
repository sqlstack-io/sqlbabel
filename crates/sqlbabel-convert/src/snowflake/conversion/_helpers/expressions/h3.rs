//! Read H3 indexes directly. Only spatial and grid operations need the extension.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::{INVALID_H3_RESOLUTION, NUMBER_OUT_OF_RANGE};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::casts::data_type_name;
use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::builtin;
use crate::snowflake::conversion::_helpers::support::scope::Emitted;
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    LITERAL_STRING, function_construct, integer_literal, unexpected_fields,
};
use crate::snowflake::conversion::constants::{H3_INDEX, VARIANT_NAME};

const HEX_DIGITS: usize = 15;
const MAX_LEVEL: u64 = 15;
const VALIDATE: &str = "H3_IS_VALID_CELL";
const LEVEL: &str = "((c >> 52) & 15)";
const PENTAGON_BASE: &str = "((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117)";
const CHILDREN: &str = "H3_CELL_TO_CHILDREN";
const TEXT_CHILDREN: &str = "H3_CELL_TO_CHILDREN_STRING";

/// Unused octal digits must be 7 and pentagons lack a first nonzero digit of 1.
fn valid() -> String {
    format!(
        "(c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,{LEVEL}),'7') \
        AND substr(d,{LEVEL}+1) = repeat('7',15-{LEVEL}) \
        AND NOT ({PENTAGON_BASE} AND regexp_matches(d,'^0*1'))"
    )
}

fn decoded(input: &str, result: &str) -> String {
    format!(
        "list_transform([{input}], lambda c: list_transform([right(printf('%o',c),15)], \
        lambda d: CASE WHEN c IS NULL THEN NULL ELSE {result} END)[1])[1]"
    )
}

pub(super) fn index(value: &Emitted, text: bool) -> String {
    let sql = &value.sql;
    if text {
        let guard = raised("Expected a canonical H3 cell spelling");
        format!(
            "list_transform([{sql}], lambda s: CASE WHEN s IS NULL THEN NULL \
            WHEN length(s) < 15 THEN 0 WHEN regexp_full_match(s,'[0-9a-fA-F]{{15}}') \
            THEN ('0x' || s)::BIGINT ELSE {guard} END)[1]"
        )
    } else {
        let overflow = raised(&tagged_message(
            NUMBER_OUT_OF_RANGE,
            "H3 index outside signed 64-bit range",
        ));
        format!(
            "list_transform([{sql}], lambda n: CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL \
            THEN {overflow} ELSE try_cast(n AS BIGINT) END)[1]"
        )
    }
}

fn ancestor(cell: &str, level: &str) -> String {
    format!(
        "(({cell} & ~(15::BIGINT << 52)) | ({level}::BIGINT << 52) | ((1::BIGINT << (45 - 3*{level})) - 1))"
    )
}

fn member(node: &Value, text: bool, target: u64) -> Option<String> {
    let cast = node.get("cast")?.as_object()?;
    if !unexpected_fields(cast, &["this", "to"]).is_empty()
        || data_type_name(cast.get("to")?)? != VARIANT_NAME
    {
        return None;
    }
    let literal = cast.get("this")?;
    let id = if text {
        let s = literal.pointer("/literal/value")?.as_str()?;
        if literal.pointer("/literal/literal_type")? != LITERAL_STRING
            || s.len() != HEX_DIGITS
            || !s
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return None;
        }
        match u64::from_str_radix(s, 16) {
            Ok(id) => id,
            Err(_) => return None,
        }
    } else {
        integer_literal(literal)?
    };
    let id = format!("{}::BIGINT", i64::try_from(id).ok()?);
    let check = decoded(&id, &format!("{} AND {LEVEL} = {target}", valid()));
    Some(format!("{check} AND {} = c", ancestor(&id, LEVEL)))
}

pub(super) fn number(precision: u8) -> SnowflakeType {
    SnowflakeType::Number {
        precision,
        scale: 0,
    }
}

fn children<'a>(
    reader: &str,
    args: &'a [Value],
    site: Site<'_>,
) -> Option<(&'static str, &'a Value, (String, SnowflakeType))> {
    let last = args.last()?;
    let (name, [cell, resolution]) = [CHILDREN, TEXT_CHILDREN]
        .into_iter()
        .find_map(|name| Some((name, builtin(last, name, site)?)))?
    else {
        return None;
    };
    let target = integer_literal(resolution)?;
    let (sql, ty) = match (reader, args) {
        ("ARRAY_SIZE" | "IS_NULL", [_]) => (
            format!(
                "(CASE {target}-{LEVEL} WHEN 0 THEN 1 WHEN 1 THEN IF({PENTAGON_BASE} AND NOT regexp_matches(d,'[1-6]'),6,7) ELSE IF({PENTAGON_BASE} AND NOT regexp_matches(d,'[1-6]'),41,49) END)::DECIMAL(9,0)"
            ),
            number(9),
        ),
        ("ARRAY_CONTAINS", [needle, _]) => (
            member(needle, name == TEXT_CHILDREN, target)?,
            SnowflakeType::Boolean,
        ),
        _ => return None,
    };
    let invalid = resolution_error();
    let guard = raised("Expected at most two H3 child levels");
    Some((
        name,
        cell,
        (
            format!(
                "CASE WHEN {target} NOT BETWEEN {LEVEL} AND 15 THEN {invalid} WHEN {target}-{LEVEL} > 2 THEN {guard} ELSE {sql} END"
            ),
            ty,
        ),
    ))
}

fn resolution_error() -> String {
    raised(&tagged_message(
        INVALID_H3_RESOLUTION,
        "Invalid H3 target resolution",
    ))
}

pub(super) fn read(name: &str, args: &[Value], site: Site<'_>) -> Result<Option<Emitted>, Refusal> {
    if let Some(result) = super::h3_native::read(name, args, site)? {
        return Ok(Some(result));
    }
    let (name, cell, child) = match (name, args) {
        (
            "H3_IS_VALID_CELL" | "H3_IS_PENTAGON" | "H3_GET_RESOLUTION" | "H3_INT_TO_STRING"
            | "H3_STRING_TO_INT",
            [cell],
        )
        | ("H3_CELL_TO_PARENT", [cell, _]) => (name, cell, None),
        (CHILDREN | TEXT_CHILDREN, [cell, target])
            if integer_literal(target).is_some_and(|n| n > MAX_LEVEL) =>
        {
            (
                name,
                cell,
                Some((
                    format!("CAST({} AS JSON)", resolution_error()),
                    SnowflakeType::SemiStructured,
                )),
            )
        }
        ("ARRAY_SIZE" | "IS_NULL" | "ARRAY_CONTAINS", _) => {
            let Some((name, cell, child)) = children(name, args, site) else {
                return Ok(None);
            };
            (name, cell, Some(child))
        }
        _ => return Ok(None),
    };
    let _rule = site.context.log.rule(H3_INDEX);
    let invalid = || {
        outside_conditions(
            function_construct(name),
            "expected an H3 cell and a literal hierarchy level".to_owned(),
        )
    };
    let value = convert_expression(cell, site)?;
    let text = match value.data_type {
        SnowflakeType::Varchar if !matches!(name, "H3_INT_TO_STRING" | CHILDREN) => true,
        SnowflakeType::Number { scale: 0, .. }
            if !matches!(name, "H3_STRING_TO_INT" | TEXT_CHILDREN) =>
        {
            false
        }
        _ => return Err(invalid()),
    };
    let input = index(&value, text);
    if name == VALIDATE {
        return Ok(Some(Emitted::new(
            decoded(&input, &valid()),
            SnowflakeType::Boolean,
        )));
    }
    let (sql, ty) = match (name, args) {
        ("H3_GET_RESOLUTION", _) => (format!("{LEVEL}::DECIMAL(2,0)"), number(2)),
        ("H3_IS_PENTAGON", _) => (
            format!("{PENTAGON_BASE} AND NOT regexp_matches(d,'[1-6]')"),
            SnowflakeType::Boolean,
        ),
        ("H3_INT_TO_STRING", _) => ("lower(hex(c))".to_owned(), SnowflakeType::Varchar),
        ("H3_STRING_TO_INT", _) => ("c::DECIMAL(18,0)".to_owned(), number(18)),
        ("H3_CELL_TO_PARENT", [_, level]) => {
            let target = integer_literal(level).ok_or_else(invalid)?;
            let parent = ancestor("c", &target.min(MAX_LEVEL).to_string());
            let (sql, ty) = if text {
                (format!("lower(hex({parent}))"), SnowflakeType::Varchar)
            } else {
                (format!("{parent}::DECIMAL(18,0)"), number(18))
            };
            let error = resolution_error();
            (
                format!("CASE WHEN {target} > {LEVEL} THEN {error} ELSE {sql} END"),
                ty,
            )
        }
        _ => child.ok_or_else(invalid)?,
    };
    let guard = raised("Expected a valid H3 cell");
    let output = format!("CASE WHEN {} THEN {sql} ELSE {guard} END", valid());
    Ok(Some(Emitted::new(decoded(&input, &output), ty)))
}
