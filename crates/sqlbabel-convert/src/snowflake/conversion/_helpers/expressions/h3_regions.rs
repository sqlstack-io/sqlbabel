//! Bounded WKT and cell lists. Check the expansion before calling native H3.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::{H3_LEVEL, H3_LIMIT, H3_MIXED};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::casts::data_type_name;
use crate::snowflake::conversion::_helpers::expressions::h3_native::{as_cells, unsupported};
use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::builtin;
use crate::snowflake::conversion::_helpers::support::scope::Emitted;
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::integer_literal;
use crate::snowflake::conversion::_helpers::support::tree::unexpected_fields;

const COORD: &str = r"-?[0-9]{1,3}(?:\.[0-9]{1,9})?";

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
    let (ty, pattern) = if name.ends_with("_STRINGS") {
        ("VARCHAR", r#""[0-9a-f]{15}""#)
    } else {
        ("BIGINT", "[0-9]{18}")
    };
    let guard = raised("Expected a bounded list of valid H3 cells");
    let action = if let Some(level) = target {
        let mixed = raised(&tagged_message(H3_MIXED, "Invalid H3 uncompact resolution"));
        format!(
            "WHEN {level}>15 OR {level}<list_max(rs) THEN {mixed} WHEN {level}-list_min(rs)>2 THEN {guard} ELSE h3_uncompact_cells(xs,{level})"
        )
    } else {
        let native = if site.placement.order_free {
            "h3_compact_cells(xs)".to_owned()
        } else {
            let order = raised("H3 cell order requires a size or membership reader");
            format!(
                "list_transform([h3_compact_cells(xs)],lambda cells: IF(len(cells)>1,{order},cells))[1]"
            )
        };
        format!(
            "WHEN len(xs)=2 THEN xs WHEN list_min(rs)<>list_max(rs) OR len(xs)<>list_unique(xs) THEN {guard} ELSE {native}"
        )
    };
    Ok(Emitted::new(
        format!(
            r"list_transform([{}],lambda j: CASE WHEN j IS NULL THEN NULL WHEN NOT regexp_full_match(j,'\[ *{pattern}( *, *{pattern})* *\]') THEN {guard} ELSE list_transform([CAST(j::JSON AS {ty}[])],lambda xs: list_transform([list_transform(xs,lambda c: h3_get_resolution(c))],lambda rs: to_json(CASE WHEN len(xs)>64 OR NOT list_bool_and(list_transform(xs,lambda c: h3_is_valid_cell(c))) THEN {guard} {action} END))[1])[1] END)[1]",
            value.sql
        ),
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
    let fill = if name.contains("COVERAGE") {
        format!("h3_polygon_wkt_to_cells_experimental(w,{level},'overlap')")
    } else {
        format!("h3_polygon_wkt_to_cells(w,{level})")
    };
    let cells = as_cells(&fill, name.ends_with("_STRINGS"));
    let shape = "CASE WHEN len(v)=8 THEN (v[3]-v[1])*(v[6]-v[2])<>(v[5]-v[1])*(v[4]-v[2]) ELSE v[1]=v[7] AND v[3]=v[5] AND v[2]=v[4] AND v[6]=v[8] AND v[1]<>v[3] AND v[2]<>v[6] END";
    let crossed = "len(v)=10 AND v[1]=v[7] AND v[3]=v[5] AND v[2]=v[6] AND v[4]=v[8] AND v[1]<>v[3] AND v[2]<>v[4]";
    let bounds =
        "list_min(y)>= -80 AND list_max(y)<=80 AND list_min(x)>= -170 AND list_max(x)<=170";
    let sql = format!(
        r"list_transform([{wkt}],lambda w: CASE WHEN w IS NULL THEN NULL WHEN NOT regexp_full_match(w,'POLYGON\(\({COORD} {COORD}(,{COORD} {COORD}){{3,4}}\)\)') THEN {guard} ELSE
        list_transform([regexp_extract_all(w,'{COORD}')::DOUBLE[]],lambda v:
        list_transform([list_slice(v,1,-1,2)],lambda x: list_transform([list_slice(v,2,-1,2)],lambda y:
        CASE WHEN v[1]<>v[-2] OR v[2]<>v[-1] OR NOT ({bounds}) THEN {guard}
        WHEN {allow} AND {crossed} THEN NULL WHEN NOT ({shape}) THEN {guard}
        WHEN {level}>15 THEN {invalid}
        WHEN {level}=15 AND len(v)=10 AND abs(v[1]-v[3]) BETWEEN 10 AND 30 AND abs(v[2]-v[6]) BETWEEN 10 AND 30 THEN {overflow}
        WHEN {level}>9 OR list_max(x)-list_min(x)>0.001 OR list_max(y)-list_min(y)>0.001 THEN {guard}
        ELSE {cells} END)[1])[1])[1] END)[1]"
    );
    Ok(Emitted::new(sql, SnowflakeType::SemiStructured))
}
