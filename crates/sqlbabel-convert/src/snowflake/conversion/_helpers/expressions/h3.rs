//! Read H3 indexes directly. Only spatial and grid operations need the extension.

use serde_json::Value;
use sqlbabel_blocks::h3::main::child_read::child_read;
use sqlbabel_blocks::h3::main::h3_ancestor::h3_ancestor;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::spatial::constants::{LEVEL, PENTAGON_BASE};
use sqlbabel_blocks::spatial::main::cell_index::cell_index;
use sqlbabel_blocks::spatial::main::decoded::decoded;
use sqlbabel_blocks::spatial::main::valid::valid;
use sqlbabel_blocks::steps::constants::{CHILD_CONTAINS_ID, CHILD_COUNT_ID};
use sqlbabel_blocks::steps::main::marked::marked;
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
use crate::snowflake::conversion::models::ChildRead;

const HEX_DIGITS: usize = 15;
const MAX_LEVEL: u64 = 15;
const VALIDATE: &str = "H3_IS_VALID_CELL";
const CHILDREN: &str = "H3_CELL_TO_CHILDREN";
const TEXT_CHILDREN: &str = "H3_CELL_TO_CHILDREN_STRING";

pub(super) fn index(value: &Emitted, text: bool) -> String {
    let overflow = (!text).then(|| {
        raised(&tagged_message(
            NUMBER_OUT_OF_RANGE,
            "H3 index outside signed 64-bit range",
        ))
    });
    cell_index(&value.sql, overflow.as_deref())
}

fn member(node: &Value, text: bool) -> Option<String> {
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
    Some(format!("{}::BIGINT", i64::try_from(id).ok()?))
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
) -> Option<(&'static str, &'a Value, ChildRead)> {
    let last = args.last()?;
    let (name, [cell, resolution]) = [CHILDREN, TEXT_CHILDREN]
        .into_iter()
        .find_map(|name| Some((name, builtin(last, name, site)?)))?
    else {
        return None;
    };
    let target = integer_literal(resolution)?;
    let needle = match (reader, args) {
        ("ARRAY_SIZE" | "IS_NULL", [_]) => None,
        ("ARRAY_CONTAINS", [needle, _]) => Some(member(needle, name == TEXT_CHILDREN)?),
        _ => return None,
    };
    Some((name, cell, ChildRead { target, needle }))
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
            (name, cell, None)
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
    if matches!(name, CHILDREN | TEXT_CHILDREN) {
        let Some(ChildRead { target, needle }) = child else {
            return Ok(Some(Emitted::new(
                child_read(&input, None, None),
                SnowflakeType::SemiStructured,
            )));
        };
        let level = target.to_string();
        let (id, ty) = if needle.is_some() {
            (CHILD_CONTAINS_ID, SnowflakeType::Boolean)
        } else {
            (CHILD_COUNT_ID, number(9))
        };
        let mut operands = vec![input.as_str(), level.as_str()];
        if let Some(value) = needle.as_deref() {
            operands.push(value);
        }
        let sql = marked(id, &operands, &[], site.context.log).map_err(|_| invalid())?;
        return Ok(Some(Emitted::new(sql, ty)));
    }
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
            let parent = h3_ancestor("c", &target.min(MAX_LEVEL).to_string());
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
        _ => return Err(invalid()),
    };
    let guard = raised("Expected a valid H3 cell");
    let output = format!("CASE WHEN {} THEN {sql} ELSE {guard} END", valid());
    Ok(Some(Emitted::new(decoded(&input, &output), ty)))
}
