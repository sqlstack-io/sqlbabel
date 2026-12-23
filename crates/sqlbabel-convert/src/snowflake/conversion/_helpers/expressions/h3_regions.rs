//! Bounded WKT and cell lists. Check the expansion before calling native H3.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::spatial::constants::H3_COMPACT_CELLS;
use sqlbabel_blocks::spatial::main::h3_cell_list::h3_cell_list;
use sqlbabel_blocks::spatial::main::h3_compact_action::h3_compact_action;
use sqlbabel_blocks::spatial::main::h3_ordered_cells::h3_ordered_cells;
use sqlbabel_blocks::spatial::main::h3_polygon_cells::h3_polygon_cells;
use sqlbabel_blocks::spatial::main::h3_uncompact_action::h3_uncompact_action;
use sqlbabel_diagnostics::failures::constants::{H3_LEVEL, H3_LIMIT, H3_MIXED};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::casts::data_type_name;
use crate::snowflake::conversion::_helpers::expressions::h3_native::unsupported;
use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::builtin;
use crate::snowflake::conversion::_helpers::support::scope::Emitted;
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::integer_literal;
use crate::snowflake::conversion::_helpers::support::tree::unexpected_fields;

use sqlbabel_blocks::spatial::constants::H3_WKT_COORD as COORD;

fn geography(node: &Value, site: Site<'_>) -> Result<(String, bool), Refusal> {
    let (wkt, allow) = match builtin(node, "TO_GEOGRAPHY", site) {
        Some([wkt]) => (wkt, false),
        Some([wkt, flag]) if flag.pointer("/boolean/value") == Some(&Value::Bool(true)) => {
            (wkt, true)
        }
        _ => return Err(unsupported("TO_GEOGRAPHY")),
    };
    let value = convert_expression(wkt, site)?;
    if value.data_type != SnowflakeType::Varchar {
        return Err(unsupported("TO_GEOGRAPHY"));
    }
    Ok((value.sql, allow))
}

pub(super) fn coordinates(node: &Value, site: Site<'_>) -> Result<String, Refusal> {
    let (wkt, _) = geography(node, site)?;
    let guard = raised("Expected a longitude and latitude WKT point");
    Ok(format!(
        r"list_transform([{wkt}],lambda w: CASE WHEN w IS NULL THEN NULL WHEN regexp_full_match(w,'POINT\({COORD} {COORD}\)') THEN list_reverse(regexp_extract_all(w,'{COORD}')::DOUBLE[]) ELSE {guard} END)[1]"
    ))
}

pub(super) fn compact(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let refuse = || unsupported(name);
    let (input, target) = match args {
        [a] if name.starts_with("H3_COMPACT_") => (a, None),
        [a, r] if name.starts_with("H3_UNCOMPACT_") => (
            a,
            Some(
                integer_literal(r)
                    .filter(|n| *n <= i32::MAX as u64)
                    .ok_or_else(refuse)?,
            ),
        ),
        _ => return Err(refuse()),
    };
    let cast = input
        .get("cast")
        .and_then(Value::as_object)
        .ok_or_else(refuse)?;
    if !unexpected_fields(cast, &["this", "to"]).is_empty()
        || cast.get("to").and_then(data_type_name).as_deref() != Some("ARRAY")
    {
        return Err(refuse());
    }
    let Some([json]) = builtin(cast.get("this").ok_or_else(refuse)?, "PARSE_JSON", site) else {
        return Err(refuse());
    };
    let value = convert_expression(json, site.order_free(false))?;
    if value.data_type != SnowflakeType::Varchar {
        return Err(refuse());
    }
    let guard = raised("Expected a bounded list of valid H3 cells");
    let action = if let Some(level) = target {
        let mixed = raised(&tagged_message(H3_MIXED, "Invalid H3 uncompact resolution"));
        h3_uncompact_action(&level.to_string(), &mixed, &guard)
    } else if site.placement.order_free {
        h3_compact_action(H3_COMPACT_CELLS, &guard)
    } else {
        let order = raised("H3 cell order requires a size or membership reader");
        h3_compact_action(&h3_ordered_cells(H3_COMPACT_CELLS, &order), &guard)
    };
    Ok(Emitted::new(
        h3_cell_list(&value.sql, name.ends_with("_STRINGS"), &action, &guard),
        SnowflakeType::SemiStructured,
    ))
}

pub(super) fn polygon(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [geo, res] = args else {
        return Err(unsupported(name));
    };
    let level = integer_literal(res)
        .filter(|n| *n <= i32::MAX as u64)
        .ok_or_else(|| unsupported(name))?;
    let (wkt, allow) = geography(geo, site)?;
    let attempt = name.starts_with("H3_TRY_");
    let overflow = if attempt {
        "NULL".to_owned()
    } else {
        raised(&tagged_message(H3_LIMIT, "H3 cell limit exceeded"))
    };
    let invalid = if attempt {
        "NULL".to_owned()
    } else {
        raised(&tagged_message(H3_LEVEL, "Invalid H3 resolution"))
    };
    let guard = raised("Expected a small triangular or rectangular H3 polygon");
    let sql = h3_polygon_cells(
        (&wkt, &level.to_string()),
        (name.ends_with("_STRINGS"), name.contains("COVERAGE"), allow),
        (&guard, &invalid, &overflow),
    );
    Ok(Emitted::new(sql, SnowflakeType::SemiStructured))
}
