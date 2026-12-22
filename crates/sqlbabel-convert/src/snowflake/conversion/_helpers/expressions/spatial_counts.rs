//! Spatial integers retain the recorded signed width rather than a decimal precision.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::spatial::main::bounds::bounds;
use sqlbabel_blocks::spatial::main::coordinates::coordinates;
use sqlbabel_diagnostics::failures::constants::INCOMPATIBLE_SRID;
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::geometry::{direct_geography, geometry};
use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::builtin;
use crate::snowflake::conversion::_helpers::support::scope::Emitted;
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::constants::GEOMETRY_READER;

const COORD: &str = "(0|-?([1-9]|[1-7][0-9]|80))";

/// Like shapes form a multi-geometry; unlike shapes keep their individual type tags.
pub(super) fn collection(
    reader: &str,
    node: &Value,
    site: Site<'_>,
) -> Result<Option<Emitted>, Refusal> {
    let Some([left, right]) = builtin(node, "ST_COLLECT", site) else {
        return Ok(None);
    };
    if !direct_geography(left) || !direct_geography(right) {
        return Ok(None);
    }
    let _rule = site.context.log.rule(GEOMETRY_READER);
    let (Some(a), Some(b)) = (geometry(left, site, true)?, geometry(right, site, true)?) else {
        return Ok(None);
    };
    let guard = raised("Expected two non-null points or lines");
    let value = match reader {
        "ST_NPOINTS" => "len(string_split(p[1],',')) + len(string_split(p[2],','))",
        _ => {
            "ST_AsGeoJSON((CASE WHEN starts_with(p[1],'POINT(') AND starts_with(p[2],'POINT(') \
            THEN 'MULTIPOINT(' || substr(p[1],6) || ',' || substr(p[2],6) || ')' \
            WHEN starts_with(p[1],'LINESTRING(') AND starts_with(p[2],'LINESTRING(') \
            THEN 'MULTILINESTRING(' || substr(p[1],11) || ',' || substr(p[2],11) || ')' \
            ELSE 'GEOMETRYCOLLECTION(' || p[1] || ',' || p[2] || ')' END)::GEOMETRY)"
        }
    };
    let sql = format!(
        "list_transform([[({a})['wkt'],({b})['wkt']]],lambda p: CASE \
         WHEN regexp_matches(p[1],'^(POINT|LINESTRING)[(]') AND regexp_matches(p[2],'^(POINT|LINESTRING)[(]') \
         THEN {value} ELSE {guard} END)[1]"
    );
    Ok(Some(match reader {
        "ST_NPOINTS" => Emitted::new(sql, SnowflakeType::SpatialPointCount),
        _ => super::objects::semi_structured(sql),
    }))
}

/// Count vertices including a ring's closing point. Only validated single shapes reach the reader.
pub(super) fn read(
    reader: &str,
    shape: &Value,
    site: Site<'_>,
) -> Result<Option<Emitted>, Refusal> {
    let _rule = site.context.log.rule(GEOMETRY_READER);
    let guard = raised("Expected a point, line or simple ring");
    if let Some([left, right]) = builtin(shape, "ST_MAKELINE", site)
        && matches!(reader, "ST_NPOINTS")
    {
        return line_read(reader, [left, right], site);
    }
    if let Some([text]) = builtin(shape, "TO_GEOGRAPHY", site) {
        let text = convert_expression(text, site)?;
        if text.data_type != SnowflakeType::Varchar {
            return Ok(None);
        }
        let xy = format!("{COORD} {COORD}");
        let points = coordinates("w");
        let ring = bounds("w");
        let valid = format!(
            "list_transform([{points}],lambda p: CASE \
            WHEN regexp_full_match(w,'POINT[(]{xy}[)]') THEN true \
            WHEN regexp_full_match(w,'LINESTRING[(]{xy}(,{xy})+[)]') THEN list_unique(p)=len(p) \
            WHEN regexp_full_match(w,'POLYGON[(][(]{xy}(,{xy}){{3}}[)][)]') THEN p[1]=p[4] AND list_unique(p)=3 AND \
            (p[2][1]-p[1][1])*(p[3][2]-p[1][2]) <> (p[2][2]-p[1][2])*(p[3][1]-p[1][1]) \
            WHEN regexp_full_match(w,'POLYGON[(][(]{xy}(,{xy}){{4}}[)][)]') THEN {ring} IS NOT NULL ELSE false END)[1]"
        );
        return Ok(Some(integer(
            reader,
            &format!("upper({})", text.sql),
            &valid,
            &guard,
        )));
    }
    let (wkt, valid) = if let Some([line]) = builtin(shape, "ST_MAKEPOLYGON", site)
        && let Some([text]) = builtin(line, "TO_GEOGRAPHY", site)
    {
        let text = convert_expression(text, site)?;
        if text.data_type != SnowflakeType::Varchar {
            return Ok(None);
        }
        let line = format!("LINESTRING[(]{COORD} {COORD}(,{COORD} {COORD}){{4}}[)]");
        let rectangle = bounds("w");
        return Ok(Some(integer(
            reader,
            &format!(
                "list_transform([upper({})],lambda s: CASE WHEN s IS NULL THEN NULL WHEN regexp_full_match(s,'{line}') THEN 'POLYGON(' || substr(s,11) || ')' ELSE {guard} END)[1]",
                text.sql
            ),
            &format!("{rectangle} IS NOT NULL"),
            &guard,
        )));
    } else if let Some([point]) = builtin(shape, "ST_ENVELOPE", site)
        && direct_geography(point)
    {
        (point, "starts_with(w,'POINT(')")
    } else {
        (shape, "regexp_matches(w,'^(POINT|LINESTRING|POLYGON)[(]')")
    };
    let Some(sql) = geometry(wkt, site, true)? else {
        return Ok(None);
    };
    Ok(Some(integer(
        reader,
        &format!("({sql})['wkt']"),
        valid,
        &guard,
    )))
}

fn integer(reader: &str, input: &str, valid: &str, guard: &str) -> Emitted {
    let (value, kind) = match reader {
        "ST_DIMENSION" => (
            "(CASE WHEN starts_with(w,'POINT') THEN 0 WHEN starts_with(w,'LINESTRING') THEN 1 ELSE 2 END)::TINYINT",
            SnowflakeType::SpatialDimension,
        ),
        _ => ("len(string_split(w,','))", SnowflakeType::SpatialPointCount),
    };
    Emitted::new(
        format!(
            "list_transform([{input}],lambda w: CASE WHEN w IS NULL THEN NULL WHEN {valid} THEN {value} ELSE {guard} END)[1]"
        ),
        kind,
    )
}

/// The original endpoints and reference survive joining the coordinate sequences.
pub(super) fn line_property(
    reader: &str,
    node: &Value,
    site: Site<'_>,
) -> Result<Option<Emitted>, Refusal> {
    if matches!(reader, "ST_X") {
        for end in ["ST_STARTPOINT", "ST_ENDPOINT"] {
            if let Some([line]) = builtin(node, end, site)
                && let Some([a, b]) = builtin(line, "ST_MAKELINE", site)
            {
                return line_read(end, [a, b], site);
            }
        }
    } else if matches!(reader, "ST_SRID")
        && let Some([a, b]) = builtin(node, "ST_MAKELINE", site)
    {
        return line_read(reader, [a, b], site);
    }
    Ok(None)
}

/// For incompatible planar inputs, verify the resolved references before reporting a source error.
pub(super) fn incompatible_line(
    left: &Value,
    right: &Value,
    site: Site<'_>,
) -> Result<Option<Emitted>, Refusal> {
    let reference = |node| match builtin(node, "TO_GEOMETRY", site)? {
        [_] => Some(0),
        [_, id] => crate::snowflake::conversion::_helpers::support::tree::integer_literal(id),
        _ => None,
    };
    if reference(left)
        .zip(reference(right))
        .is_none_or(|(a, b)| a == b)
    {
        return Ok(None);
    }
    let _rule = site.context.log.rule(GEOMETRY_READER);
    let (Some(a), Some(b)) = (geometry(left, site, false)?, geometry(right, site, false)?) else {
        return Ok(None);
    };
    let mismatch = raised(&tagged_message(INCOMPATIBLE_SRID, "Incompatible SRID"));
    let guard = raised("A raw line with matching references is unsupported");
    Ok(Some(Emitted::new(
        format!(
            "list_transform([row({a},{b})],lambda pair: CASE \
             WHEN pair[1]['wkt'] IS NULL OR pair[2]['wkt'] IS NULL THEN NULL \
             WHEN pair[1]['srid'] <> pair[2]['srid'] THEN {mismatch} ELSE {guard} END)[1]"
        ),
        SnowflakeType::Null,
    )))
}

/// Join the two coordinate sequences in input order. Do not expose a reconstructed shape.
fn line_read(
    reader: &str,
    [left, right]: [&Value; 2],
    site: Site<'_>,
) -> Result<Option<Emitted>, Refusal> {
    let _rule = site.context.log.rule(GEOMETRY_READER);
    let guard = raised("Expected distinct points for a line");
    let mismatch = raised(&tagged_message(INCOMPATIBLE_SRID, "Incompatible SRID"));
    let (value, kind) = match reader {
        "ST_NPOINTS" => ("len(p)", SnowflakeType::SpatialPointCount),
        "ST_STARTPOINT" => ("p[1][1]::DOUBLE", SnowflakeType::Float),
        "ST_ENDPOINT" => ("p[-1][1]::DOUBLE", SnowflakeType::Float),
        "ST_SRID" => (
            "pair[1]['srid']::DECIMAL(38,0)",
            SnowflakeType::Number {
                precision: 38,
                scale: 0,
            },
        ),
        _ => return Ok(None),
    };
    let (a, b, valid) = if let (Some([a]), Some([b])) = (
        builtin(left, "TO_GEOGRAPHY", site),
        builtin(right, "TO_GEOGRAPHY", site),
    ) {
        let a = convert_expression(a, site)?;
        let b = convert_expression(b, site)?;
        if a.data_type != SnowflakeType::Varchar
            || b.data_type != SnowflakeType::Varchar
            || matches!(reader, "ST_SRID")
        {
            return Ok(None);
        }
        let wrapped = |sql: String| format!("struct_pack(wkt := upper({sql}),srid := 4326)");
        let xy = format!("[(]{COORD} {COORD}[)]");
        (
            wrapped(a.sql),
            wrapped(b.sql),
            format!("(POINT{xy}|MULTIPOINT[(]{xy}(,{xy})+[)])"),
        )
    } else {
        let (Some(a), Some(b)) = (geometry(left, site, false)?, geometry(right, site, false)?)
        else {
            return Ok(None);
        };
        (a, b, "(POINT|LINESTRING)[(].+[)]".to_owned())
    };
    let points = coordinates("pair[1]['wkt'] || ',' || pair[2]['wkt']");
    Ok(Some(Emitted::new(
        format!(
            "list_transform([row({a},{b})],lambda pair: CASE \
        WHEN pair[1]['wkt'] IS NULL OR pair[2]['wkt'] IS NULL THEN NULL \
        WHEN pair[1]['srid'] <> pair[2]['srid'] THEN {mismatch} \
        WHEN regexp_full_match(pair[1]['wkt'],'{valid}') AND regexp_full_match(pair[2]['wkt'],'{valid}') \
        THEN list_transform([{points}],lambda p: CASE WHEN list_unique(p)=len(p) THEN {value} ELSE {guard} END)[1] ELSE {guard} END)[1]"
        ),
        kind,
    )))
}
