//! Keep the spatial reference alongside the shape: DuckDB discards it when reading EWKB.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::failures::constants::{INVALID_WKB, INVALID_WKT};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::constants::MAX_PRECISION;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::scalar::{call_name, convert_expression};
use crate::snowflake::conversion::_helpers::support::scope::Emitted;
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    function_construct, integer_literal, list, node_kind, payload_object, require_understood,
};
use crate::snowflake::conversion::constants::GEOMETRY_READER;

pub(crate) fn geometry_reader(
    name: &str,
    node: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let sql = geometry(node, site)?.ok_or_else(|| {
        outside_conditions(
            construct.clone(),
            "expected a geometry constructor".to_owned(),
        )
    })?;
    Ok(match name {
        "ST_ASWKT" => Emitted::new(format!("({sql})['wkt']"), SnowflakeType::Varchar),
        _ => Emitted::new(
            format!("CAST(({sql})['srid'] AS DECIMAL(38,0))"),
            SnowflakeType::Number {
                precision: MAX_PRECISION,
                scale: 0,
            },
        ),
    })
}

/// Only scalar readers and NULL checks may consume this private pair.
pub(crate) fn geometry(node: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
    let Some(("function", payload)) = node_kind(node) else {
        return Ok(None);
    };
    let name = call_name(payload);
    let binary = match name.as_str() {
        "ST_GEOMETRYFROMWKT"
        | "ST_GEOMETRYFROMEWKT"
        | "ST_GEOMETRYFROMTEXT"
        | "ST_GEOMFROMWKT"
        | "ST_GEOMFROMEWKT"
        | "ST_GEOMFROMTEXT" => false,
        "ST_GEOMETRYFROMWKB" | "ST_GEOMETRYFROMEWKB" | "ST_GEOMFROMWKB" | "ST_GEOMFROMEWKB" => true,
        _ => return Ok(None),
    };
    if site.context.schema.functions.contains_key(&name)
        || site.context.options.overrides.contains_key(&name)
    {
        return Ok(None);
    }
    let _rule = site.context.log.rule(GEOMETRY_READER);
    let construct = function_construct(&name);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["name", "args"], &construct)?;
    let invalid = || {
        outside_conditions(
            construct.clone(),
            "expected text and an optional nonnegative literal SRID".to_owned(),
        )
    };
    let (input, srid) = match list(payload, "args") {
        [value] => (value, "NULL::INTEGER".to_owned()),
        [value, id] => (
            value,
            i32::try_from(integer_literal(id).ok_or_else(invalid)?)
                .map_err(|_| invalid())?
                .to_string(),
        ),
        _ => return Err(invalid()),
    };
    let value = convert_expression(input, site)?;
    if value.data_type != SnowflakeType::Varchar {
        return Err(invalid());
    }
    let unsupported = raised("Outside the supported planar geometry domain");
    let (shape, reference, failure) = if binary {
        (
            format!(
                "CASE WHEN regexp_full_match(s,'01010000(00|20[0-9A-F]{{8}})([0-9A-F]{{2}}){{0,16}}') THEN try_cast(unhex(s) AS GEOMETRY) ELSE {unsupported} END"
            ),
            "CASE WHEN starts_with(s,'0101000020') THEN CAST('0x' || substr(s,17,2) || substr(s,15,2) || substr(s,13,2) || substr(s,11,2) AS INTEGER) END",
            INVALID_WKB,
        )
    } else {
        (
            "try_cast(regexp_replace(s, '^SRID=[0-9]+;', '') AS GEOMETRY)".to_owned(),
            "CAST(nullif(regexp_extract(s,'^SRID=([0-9]+);',1),'') AS INTEGER)",
            INVALID_WKT,
        )
    };
    let malformed = raised(&tagged_message(failure, "Error parsing geometry input"));
    let coordinate = "-?[0-9]{1,12} -?[0-9]{1,12}";
    Ok(Some(format!(
        "list_transform([upper({})], lambda s: CASE WHEN s IS NULL THEN NULL ELSE \
         list_transform([row(replace(replace(CAST({shape} AS VARCHAR), ' (', '('), ', ', ','), {reference})], lambda g: \
         CASE WHEN g[1] IS NULL THEN {malformed} WHEN g[2] <> {srid} THEN {unsupported} \
         WHEN regexp_full_match(g[1], 'POINT\\({coordinate}\\)|LINESTRING\\({coordinate}(,{coordinate})+\\)') \
         THEN struct_pack(wkt := g[1], srid := coalesce(g[2], {srid}, 0)) ELSE {unsupported} END)[1] END)[1]",
        value.sql
    )))
}
