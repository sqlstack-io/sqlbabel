//! Read a scalar directly from a derived shape without rounding its coordinates through WKT.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::{INVALID_GEOHASH_PRECISION, UNSUPPORTED_SRID};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::constants::MAX_PRECISION;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::casts::number_literal_text;
use crate::snowflake::conversion::_helpers::expressions::geometry::{
    bounds, coordinates, direct_geography, geometry,
};
use crate::snowflake::conversion::_helpers::expressions::scalar::{call_name, convert_expression};
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::builtin;
use crate::snowflake::conversion::_helpers::support::scope::Emitted;
use crate::snowflake::conversion::_helpers::support::site::{Placement, Site};
use crate::snowflake::conversion::_helpers::support::tree::{integer_literal, node_kind};
use crate::snowflake::conversion::constants::GEOMETRY_READER;

const GEOHASH_DIGITS: &str = "0123456789bcdefghjkmnpqrstuvwxyz";
const LONGITUDE_LIMIT: f64 = 180.0;
const LATITUDE_LIMIT: f64 = 90.0;

fn invalid_precision(input: &str) -> Emitted {
    let error = raised(&tagged_message(
        INVALID_GEOHASH_PRECISION,
        "ST_GEOHASH precision out of range",
    ));
    Emitted::new(
        format!("CASE WHEN {input} IS NULL THEN NULL ELSE CAST({error} AS VARCHAR) END"),
        SnowflakeType::Varchar,
    )
}

/// Scale coordinates in integer nanodegrees before interleaving longitude and latitude.
pub(super) fn encode_geohash(args: &[Value], site: Site<'_>) -> Result<Option<Emitted>, Refusal> {
    let (shape, precision) = match args {
        [shape] => (shape, 20),
        [shape, n] => {
            let Some(n) = integer_literal(n) else {
                return Ok(None);
            };
            (shape, n)
        }
        _ => return Ok(None),
    };
    let text = if let Some([text]) = builtin(shape, "TO_GEOGRAPHY", site) {
        text
    } else if let Some([text, srid]) = builtin(shape, "TO_GEOMETRY", site)
        && integer_literal(srid) == Some(4326)
    {
        text
    } else {
        return Ok(None);
    };
    let input = convert_expression(text, site)?;
    if input.data_type != SnowflakeType::Varchar {
        return Ok(None);
    }
    let _rule = site.context.log.rule(GEOMETRY_READER);
    if !(1..=20).contains(&precision) {
        return Ok(Some(invalid_precision(&input.sql)));
    }
    let guard = raised("ST_GEOHASH needs a point within longitude and latitude bounds");
    let coordinate = r"-?[0-9]{1,3}(\.[0-9]{1,9})?";
    let sql = format!(
        "list_transform([{}], lambda w: CASE WHEN w IS NULL THEN NULL \
         WHEN regexp_full_match(w, 'POINT[(]{coordinate} {coordinate}[)]') THEN \
         list_transform([string_split(w[7:-2], ' ')::DECIMAL(22,9)[]], lambda p: CASE \
         WHEN abs(p[1]) < 180 AND abs(p[2]) < 90 THEN \
         list_transform([list_transform(p, lambda x,i: list_transform([(180000000000 // i)::HUGEINT], lambda h: \
         lpad(bin(((x * 1000000000)::HUGEINT + h) * 1125899906842624 // (2 * h)), 50, '0'))[1])], lambda b: \
         list_transform([array_to_string(list_transform(range(1,51), lambda j: b[1][j] || b[2][j]), '')], lambda bits: \
         array_to_string(list_transform(range(1,{precision} * 5,5), lambda k: '{GEOHASH_DIGITS}'[1 + bits[k:k+4]::BIT::INTEGER]), ''))[1])[1] \
         ELSE CAST({guard} AS VARCHAR) END)[1] ELSE CAST({guard} AS VARCHAR) END)[1]",
        input.sql
    );
    Ok(Some(Emitted::new(sql, SnowflakeType::Varchar)))
}

/// At these precisions distinct cells cannot round to the same nine-place geography WKT.
fn geography_cell(node: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
    let Some(args) = builtin(node, "ST_GEOGFROMGEOHASH", site) else {
        return Ok(None);
    };
    let (hash, precision) = match args {
        [hash] => (hash, 20),
        [hash, size] => {
            let Some(n @ 1..=20) = integer_literal(size) else {
                return Ok(None);
            };
            (hash, n)
        }
        _ => return Ok(None),
    };
    let _rule = site.context.log.rule(GEOMETRY_READER);
    let hash = convert_expression(hash, site)?;
    if hash.data_type != SnowflakeType::Varchar {
        return Ok(None);
    }
    let guard = raised("Expected a lowercase geohash cell of at most ten characters");
    Ok(Some(format!(
        "list_transform([{}],lambda h: CASE WHEN h IS NULL THEN NULL WHEN regexp_full_match(h,'[0-9bcdefghjkmnpqrstuvwxyz]{{1,20}}') AND least(len(h),{precision})<=10 THEN left(h,{precision}) ELSE CAST({guard} AS VARCHAR) END)[1]",
        hash.sql
    )))
}

pub(super) fn cell_key(node: &Value, site: Site<'_>) -> Result<Option<Emitted>, Refusal> {
    let Some([shape]) = builtin(node, "ST_ASWKT", site) else {
        return Ok(None);
    };
    Ok(geography_cell(shape, site)?.map(|key| Emitted::new(key, SnowflakeType::Varchar)))
}

/// Exclude the strip between each horizontal edge's endpoint latitude and its midpoint extreme.
pub(super) fn cell_contains(
    left: &Value,
    right: &Value,
    site: Site<'_>,
) -> Result<Option<Emitted>, Refusal> {
    let Some([lon, lat]) = builtin(right, "ST_MAKEPOINT", site) else {
        return Ok(None);
    };
    let Some(cell) = geography_cell(left, site)? else {
        return Ok(None);
    };
    let (Some(lon), Some(lat)) = (number_literal_text(lon), number_literal_text(lat)) else {
        return Ok(None);
    };
    let (Ok(x), Ok(y)) = (lon.parse::<f64>(), lat.parse::<f64>()) else {
        return Ok(None);
    };
    if !(x.abs() < LONGITUDE_LIMIT && y.abs() < LATITUDE_LIMIT) {
        return Ok(None);
    }
    let bounds = [(1, 360, "0"), (1, 360, "1"), (2, 180, "0"), (2, 180, "1")]
        .map(|(start, span, offset)| geohash_axis(start, span, offset))
        .join(",");
    let guard = raised("Geohash point near a cell edge or pole");
    let sql = format!(
        "list_transform([{cell}],lambda h: CASE WHEN h IS NULL THEN NULL ELSE \
         list_transform([array_to_string(list_transform(string_split(h,''),lambda c: lpad(bin(strpos('{GEOHASH_DIGITS}',c)-1),5,'0')),'')],lambda bits: \
         list_transform([[{bounds}]],lambda b: CASE WHEN b[3]<=-90 OR b[4]>=90 THEN {guard} \
         WHEN {x}<b[1]-1e-8 OR {x}>b[2]+1e-8 THEN FALSE WHEN {x}<=b[1]+1e-8 OR {x}>=b[2]-1e-8 THEN {guard} ELSE \
         list_transform([cos(radians(b[2]-b[1])/2)],lambda c: CASE \
         WHEN {y} BETWEEN greatest(b[3],degrees(atan(tan(radians(b[3]))/c)))+1e-8 AND least(b[4],degrees(atan(tan(radians(b[4]))/c)))-1e-8 THEN TRUE \
         WHEN {y}<least(b[3],degrees(atan(tan(radians(b[3]))/c)))-1e-8 OR {y}>greatest(b[4],degrees(atan(tan(radians(b[4]))/c)))+1e-8 THEN FALSE \
         ELSE {guard} END)[1] END)[1])[1] END)[1]"
    );
    Ok(Some(Emitted::new(sql, SnowflakeType::Boolean)))
}

/// Test nullability without exposing a shape or a NUMBER(0,0) as a scalar result.
fn null_operand(
    name: &str,
    args: &[Value],
    site: Site<'_>,
    guard: &str,
) -> Result<Option<Emitted>, Refusal> {
    let (input, prefix) = match (name, args) {
        ("ST_NPOINTS" | "ST_DIMENSION", [shape]) => {
            return Ok(geometry(shape, site, true)?
                .map(|sql| Emitted::new(sql, SnowflakeType::SemiStructured)));
        }
        ("ST_INTERPOLATE", [shape]) if direct_geography(shape) => (shape, "LINESTRING("),
        ("ST_SIMPLIFY", [shape, tolerance])
            if direct_geography(shape) && integer_literal(tolerance).is_some_and(|n| n > 0) =>
        {
            (shape, "POINT(")
        }
        ("ST_MAKELINE" | "ST_COLLECT", [left, right])
            if direct_geography(left) && direct_geography(right) =>
        {
            let (Some(l), Some(r)) = (geometry(left, site, true)?, geometry(right, site, true)?)
            else {
                return Ok(None);
            };
            let result = if matches!(name, "ST_COLLECT") {
                format!("CASE WHEN p[1] IS NULL AND p[2] IS NULL THEN {guard} ELSE 1 END")
            } else {
                format!(
                    "CASE WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL WHEN p[1] <> p[2] THEN 1 ELSE {guard} END"
                )
            };
            let sql = format!(
                "list_transform([[({l})['wkt'], ({r})['wkt']]], lambda p: CASE \
                 WHEN NOT starts_with(p[1],'POINT(') OR NOT starts_with(p[2],'POINT(') THEN {guard} ELSE {result} END)[1]"
            );
            return Ok(Some(Emitted::new(sql, SnowflakeType::Float)));
        }
        _ => return Ok(None),
    };
    Ok(geometry(input, site, true)?.map(|shape| Emitted::new(format!(
        "list_transform([({shape})['wkt']], lambda w: CASE WHEN w IS NULL THEN NULL WHEN starts_with(w,'{prefix}') THEN 1 ELSE {guard} END)[1]"
    ), SnowflakeType::Float)))
}

pub(super) fn read(reader: &str, node: &Value, site: Site<'_>) -> Result<Option<Emitted>, Refusal> {
    let Some(("function", payload)) = node_kind(node) else {
        return Ok(None);
    };
    let name = call_name(payload);
    let Some(args) = builtin(node, &name, site) else {
        return Ok(None);
    };
    let guard = raised("Outside the supported derived shape domain");
    if matches!(reader, "IS_NULL")
        && let Some(result) = null_operand(&name, args, site, &guard)?
    {
        return Ok(Some(result));
    }
    let null = match (name.as_str(), reader) {
        ("ST_BUFFER" | "ST_GEOMPOINTFROMGEOHASH", "IS_NULL") => "1",
        ("ST_BUFFER" | "ST_GEOMPOINTFROMGEOHASH", _) => &guard,
        _ => "NULL",
    };
    let (input, value) = match (name.as_str(), args) {
        ("ST_UNION_AGG" | "ST_INTERSECTION_AGG", [shape])
            if site.placement.aggregates && matches!(reader, "ST_AREA" | "IS_NULL") =>
        {
            let Some([arg]) = builtin(shape, "TO_GEOGRAPHY", site) else {
                return Ok(None);
            };
            let _rule = site.context.log.rule(GEOMETRY_READER);
            let text = convert_expression(arg, site.placed(Placement::ROW))?;
            if !matches!(text.data_type, SnowflakeType::Varchar) {
                return Ok(None);
            }
            return Ok(Some(super::geography::aggregate_area(&name, &text.sql)));
        }
        ("ST_GEOGFROMGEOHASH", _) if matches!(reader, "IS_NULL") => {
            return Ok(
                geography_cell(node, site)?.map(|sql| Emitted::new(sql, SnowflakeType::Varchar))
            );
        }
        ("ST_MAKEPOLYGON" | "ST_MAKEPOLYGONORIENTED", [input]) => {
            return polygon((reader, &name), input, site, &guard);
        }
        ("ST_GEOMFROMGEOHASH" | "ST_GEOGFROMGEOHASH", [hash, n])
            if matches!(reader, "ST_ASWKT")
                && integer_literal(n).is_some_and(|p| !(1..=20).contains(&p)) =>
        {
            let hash = convert_expression(hash, site)?;
            if hash.data_type != SnowflakeType::Varchar {
                return Ok(None);
            }
            let _rule = site.context.log.rule(GEOMETRY_READER);
            return Ok(Some(invalid_precision(&hash.sql)));
        }
        ("ST_GEOGPOINTFROMGEOHASH" | "ST_GEOMPOINTFROMGEOHASH" | "ST_GEOMFROMGEOHASH", _) => {
            let (hash, precision) = match args {
                [hash] => (hash, 20),
                [hash, n] if matches!(name.as_str(), "ST_GEOMFROMGEOHASH") => {
                    let Some(precision @ 1..=20) = integer_literal(n) else {
                        return Ok(None);
                    };
                    (hash, precision)
                }
                _ => return Ok(None),
            };
            let Some(value) = geohash(reader, matches!(name.as_str(), "ST_GEOMFROMGEOHASH")) else {
                return Ok(None);
            };
            let hash = convert_expression(hash, site)?;
            if !matches!(hash.data_type, SnowflakeType::Varchar) {
                return Ok(None);
            }
            let _rule = site.context.log.rule(GEOMETRY_READER);
            let sql = format!(
                "list_transform([{}],lambda h: CASE WHEN h IS NULL THEN {null} WHEN regexp_full_match(h,'[0-9bcdefghjkmnpqrstuvwxyz]{{1,20}}') THEN list_transform([array_to_string(list_transform(string_split(left(h,{precision}),''),lambda c: lpad(bin(strpos('{GEOHASH_DIGITS}',c) - 1),5,'0')),'')],lambda bits: {value})[1] ELSE {guard} END)[1]",
                hash.sql
            );
            return Ok(Some(Emitted::new(sql, SnowflakeType::Float)));
        }
        ("ST_UNION" | "ST_INTERSECTION" | "ST_DIFFERENCE" | "ST_SYMDIFFERENCE", [a, b])
            if direct_geography(a) && direct_geography(b) =>
        {
            let Some(value) = overlay(reader, &name, &guard) else {
                return Ok(None);
            };
            let (Some(left), Some(right)) = (geometry(a, site, true)?, geometry(b, site, true)?)
            else {
                return Ok(None);
            };
            let _rule = site.context.log.rule(GEOMETRY_READER);
            let sql = format!(
                "list_transform([row({left},{right})],lambda pair: CASE WHEN pair[1] IS NULL OR pair[2] IS NULL THEN NULL ELSE {value} END)[1]"
            );
            return Ok(Some(Emitted::new(sql, SnowflakeType::Float)));
        }
        ("ST_BUFFER", [input, radius]) if matches!(reader, "ST_AREA" | "IS_NULL") => {
            let Some(radius) = number_literal_text(radius) else {
                return Ok(None);
            };
            let Ok(radius) = radius.parse::<i32>() else {
                return Ok(None);
            };
            (input, buffer(radius, &guard))
        }
        ("ST_TRANSFORM", [input, to]) if integer_literal(to) == Some(3857) => {
            let Some(value) = mercator(reader, false, &guard) else {
                return Ok(None);
            };
            (input, value)
        }
        ("ST_TRANSFORM", [input, to]) if matches!(reader, "ST_ASWKT" | "IS_NULL") => {
            return transform_target(input, to, site, &guard);
        }
        ("ST_TRANSFORM", [input, from, to])
            if integer_literal(from) == Some(4326) && integer_literal(to) == Some(3857) =>
        {
            let Some(value) = mercator(reader, true, &guard) else {
                return Ok(None);
            };
            (input, value)
        }
        ("ST_CENTROID", [input])
            if matches!(reader, "ST_X" | "ST_Y")
                && let Some([text]) = builtin(input, "TO_GEOGRAPHY", site) =>
        {
            let _rule = site.context.log.rule(GEOMETRY_READER);
            let text = convert_expression(text, site)?;
            if !matches!(text.data_type, SnowflakeType::Varchar) {
                return Ok(None);
            }
            return Ok(Some(super::geography::centroid(reader, &text.sql, &guard)));
        }
        ("ST_ENVELOPE" | "ST_CENTROID", [input]) => {
            let Some(value) = centre_or_box(reader, &name, direct_geography(input), &guard) else {
                return Ok(None);
            };
            (input, value)
        }
        _ => return Ok(None),
    };
    let allow_geography =
        matches!(name.as_str(), "ST_ENVELOPE" | "ST_CENTROID") && direct_geography(input);
    let Some(shape) = geometry(input, site, allow_geography)? else {
        return Ok(None);
    };
    let _rule = site.context.log.rule(GEOMETRY_READER);
    let (cast, kind) = match reader {
        "ST_SRID" => (
            "DECIMAL(38,0)",
            SnowflakeType::Number {
                precision: MAX_PRECISION,
                scale: 0,
            },
        ),
        _ => ("DOUBLE", SnowflakeType::Float),
    };
    let points = coordinates("w");
    Ok(Some(Emitted::new(
        format!(
            "list_transform([{shape}],lambda g: CASE WHEN g IS NULL THEN {null} ELSE list_transform([g['wkt']],lambda w: list_transform([{points}],lambda p: ({value})::{cast})[1])[1] END)[1]"
        ),
        kind,
    )))
}

/// A clockwise ring selects the spherical complement only for the oriented constructor.
fn polygon(
    (reader, name): (&str, &str),
    input: &Value,
    site: Site<'_>,
    guard: &str,
) -> Result<Option<Emitted>, Refusal> {
    let oriented = matches!(name, "ST_MAKEPOLYGONORIENTED");
    let _rule = site.context.log.rule(GEOMETRY_READER);
    let ring = "'POLYGON(' || substr(w,11) || ')'";
    let points = coordinates("w");
    if let Some([text]) = builtin(input, "TO_GEOGRAPHY", site) {
        if !matches!(reader, "ST_AREA" | "IS_NULL") {
            return Ok(None);
        }
        let text = convert_expression(text, site)?;
        if !matches!(text.data_type, SnowflakeType::Varchar) {
            return Ok(None);
        }
        let number = "(0|-?([1-9]|[1-7][0-9]|80))";
        let line = format!("LINESTRING[(]{number} {number}(,{number} {number}){{4}}[)]");
        let rectangle = bounds(ring);
        let area = if oriented {
            "CASE WHEN signed_area < 0 THEN 4 * pi() + signed_area ELSE signed_area END"
        } else {
            "abs(signed_area)"
        };
        let sql = format!(
            "list_transform([upper({})], lambda w: CASE WHEN w IS NULL THEN NULL WHEN regexp_full_match(w,'{line}') AND {rectangle} IS NOT NULL THEN list_transform([{points}], lambda p: list_transform([2 * list_sum(list_transform([1,2,3,4], lambda i: atan(tan(radians(p[i][1] - p[i+1][1])/2) * sin(radians(p[i][2])))))], lambda signed_area: ({area}) * pow(6371010,2))[1])[1] ELSE {guard} END)[1]",
            text.sql
        );
        return Ok(Some(Emitted::new(sql, SnowflakeType::Float)));
    }
    if oriented {
        return Ok(None);
    }
    let (value, kind) = match reader {
        "ST_ASWKT" | "ST_ASTEXT" => (ring, SnowflakeType::Varchar),
        "ST_AREA" => (
            "(b[3] - b[1])::DOUBLE * (b[4] - b[2])",
            SnowflakeType::Float,
        ),
        "ST_SRID" | "IS_NULL" => (
            "g['srid']::DECIMAL(38,0)",
            SnowflakeType::Number {
                precision: MAX_PRECISION,
                scale: 0,
            },
        ),
        _ => return Ok(None),
    };
    let Some(shape) = geometry(input, site, false)? else {
        return Ok(None);
    };
    let checked_ring = if matches!(reader, "ST_ASWKT" | "ST_ASTEXT") {
        "CASE WHEN len(p) = 4 THEN 'POLYGON(' || substr(w,11,length(w) - 11) || ',' || split_part(substr(w,12),',',1) || '))' ELSE 'POLYGON(' || substr(w,11) || ')' END"
    } else {
        ring
    };
    let rectangle = bounds("r");
    let sql = format!(
        "list_transform([{shape}], lambda g: list_transform([g['wkt']], lambda w: list_transform([{points}], lambda p: CASE WHEN g IS NULL THEN NULL WHEN starts_with(w,'LINESTRING(') THEN list_transform([{checked_ring}], lambda r: list_transform([{rectangle}], lambda b: CASE WHEN b IS NOT NULL THEN {value} END)[1])[1] ELSE {guard} END)[1])[1])[1]"
    );
    Ok(Some(Emitted::new(sql, kind)))
}

/// Web Mercator on the WGS84 semimajor axis. Keep integer inputs away from the polar cutoff.
fn mercator(reader: &str, explicit: bool, guard: &str) -> Option<String> {
    let srid = if explicit { "IN (0,4326)" } else { "= 4326" };
    let value = match reader {
        "ST_X" => "6378137 * radians(p[1][1])",
        "ST_Y" => "6378137 * asinh(tan(radians(p[1][2])))",
        "ST_SRID" | "IS_NULL" => "3857",
        _ => return None,
    };
    Some(format!(
        "CASE WHEN g['srid'] {srid} AND starts_with(w,'POINT(') AND abs(p[1][1]) <= 180 AND abs(p[1][2]) <= 85 THEN {value} ELSE {guard} END"
    ))
}

/// Snowflake's round joins use eight chords per quadrant. Only a single segment has two semicircular caps.
fn buffer(radius: i32, guard: &str) -> String {
    if radius <= 0 {
        let rectangle = bounds("w");
        let inset = -2 * i64::from(radius);
        return format!(
            "list_transform([{rectangle}], lambda box: CASE WHEN least(box[3] - box[1], box[4] - box[2]) > {inset} THEN (box[3] - box[1] - {inset}) * (box[4] - box[2] - {inset}) ELSE {guard} END)[1]"
        );
    }
    format!(
        "16 * sin(pi()/16) * pow({radius},2) + CASE WHEN starts_with(w,'POINT(') THEN 0 WHEN starts_with(w,'LINESTRING(') AND len(p)=2 AND p[1]<>p[2] THEN 2.0 * {radius} * list_distance(p[1]::DOUBLE[],p[2]::DOUBLE[]) ELSE {guard} END"
    )
}

/// Alternate longitude and latitude bits, with each bit halving the remaining interval.
fn geohash(reader: &str, cell: bool) -> Option<String> {
    let offset = match (reader, cell) {
        ("IS_NULL", _) => return Some("1.0::DOUBLE".to_owned()),
        ("ST_X" | "ST_Y", false) => "0.5",
        ("ST_XMIN" | "ST_YMIN", true) => "0",
        ("ST_XMAX" | "ST_YMAX", true) => "1",
        _ => return None,
    };
    let (start, span) = if reader.starts_with("ST_X") {
        (1, 360)
    } else {
        (2, 180)
    };
    Some(geohash_axis(start, span, offset))
}

fn geohash_axis(start: u8, span: u16, offset: &str) -> String {
    format!(
        "list_transform([range({start},length(bits) + 1,2)], lambda idx: {span} * (list_sum(list_transform(idx, lambda i,j: bits[i]::DOUBLE / pow(2,j))) + {offset} / pow(2,len(idx)) - 0.5))[1]"
    )
}

fn centre_or_box(reader: &str, name: &str, spherical: bool, guard: &str) -> Option<String> {
    let point = match reader {
        "ST_X" => "p[1][1]",
        "ST_Y" => "p[1][2]",
        "ST_SRID" | "IS_NULL" => "g['srid']",
        _ => "0",
    };
    if spherical {
        if !matches!((name, reader), (_, "IS_NULL") | ("ST_ENVELOPE", "ST_X")) {
            return None;
        }
        return Some(format!(
            "CASE WHEN starts_with(w,'POINT(') THEN {point} ELSE {guard} END"
        ));
    }
    if matches!(name, "ST_CENTROID") {
        let axis = match reader {
            "ST_X" => 1,
            "ST_Y" => 2,
            "IS_NULL" | "ST_SRID" => 0,
            _ => return None,
        };
        let value = if axis == 0 {
            point.to_owned()
        } else {
            format!("(p[1][{axis}]+p[if(len(p)=2,2,3)][{axis}])/2")
        };
        let rectangle = bounds("w");
        return Some(format!(
            "CASE WHEN starts_with(w,'POINT(') THEN {point} WHEN starts_with(w,'LINESTRING(') AND len(p)=2 AND p[1]<>p[2] THEN {value} WHEN starts_with(w,'POLYGON(') AND {rectangle} IS NOT NULL THEN {value} ELSE {guard} END"
        ));
    }
    let value = match reader {
        "ST_XMIN" => "list_min(x)",
        "ST_XMAX" => "list_max(x)",
        "ST_YMIN" => "list_min(y)",
        "ST_YMAX" => "list_max(y)",
        "ST_AREA" => "(list_max(x)-list_min(x)) * (list_max(y)-list_min(y))",
        "ST_SRID" | "IS_NULL" => point,
        _ => return None,
    };
    Some(format!(
        "list_transform([list_transform(p,lambda v: v[1])],lambda x: list_transform([list_transform(p,lambda v: v[2])],lambda y: {value})[1])[1]"
    ))
}

/// Integrate the two halves of the inner arc for equal-width boxes sharing an equatorial base.
fn overlay(reader: &str, name: &str, guard: &str) -> Option<String> {
    let value = match (reader, name) {
        ("IS_NULL", "ST_INTERSECTION") => "CASE WHEN overlap < 0 THEN NULL ELSE 1 END",
        ("IS_NULL", "ST_DIFFERENCE") => "CASE WHEN b[1]<=a[1] AND b[3]>=a[3] THEN NULL ELSE 1 END",
        ("IS_NULL", "ST_SYMDIFFERENCE") => "CASE WHEN a=b THEN NULL ELSE 1 END",
        ("IS_NULL", "ST_UNION") => "1",
        ("ST_XMIN", "ST_DIFFERENCE") => "a[1]",
        ("ST_AREA", "ST_UNION") => "2*area-common",
        ("ST_AREA", "ST_INTERSECTION") => "common",
        ("ST_AREA", "ST_DIFFERENCE") => "area-common",
        ("ST_AREA", "ST_SYMDIFFERENCE") => "2*(area-common)",
        _ => return None,
    };
    let a = bounds("pair[1]['wkt']");
    let b = bounds("pair[2]['wkt']");
    let measure = if matches!(reader, "ST_XMIN") {
        format!("CASE WHEN a[1]<b[1] THEN {value} ELSE {guard} END")
    } else if matches!(reader, "IS_NULL") {
        value.to_owned()
    } else {
        format!(
            "CASE WHEN a[3]-a[1]<>b[3]-b[1] OR overlap<=0 OR a=b THEN {guard} ELSE list_transform([radians(a[3]-a[1])/2],lambda halfspan: list_transform([tan(radians(a[4]))/cos(halfspan)],lambda k: list_transform([atan(tan(halfspan)*sin(radians(a[4])))],lambda edge: list_transform([2*edge],lambda area: list_transform([2*(edge-asin(sin(halfspan-radians(overlap)/2)*k/sqrt(1+k*k)))],lambda common: ({value}))[1])[1])[1])[1])[1] END"
        )
    };
    let scale = if matches!(reader, "ST_AREA") {
        " * pow(6371010,2)"
    } else {
        ""
    };
    Some(format!(
        "list_transform([{a}],lambda a: list_transform([{b}],lambda b: CASE WHEN a[2]=0 AND b[2]=0 AND a[4]=b[4] AND a[4]>0 THEN list_transform([least(a[3],b[3])-greatest(a[1],b[1])],lambda overlap: ({measure}){scale})[1] ELSE {guard} END)[1])[1]"
    ))
}

fn transform_target(
    input: &Value,
    to: &Value,
    site: Site<'_>,
    guard: &str,
) -> Result<Option<Emitted>, Refusal> {
    let _rule = site.context.log.rule(GEOMETRY_READER);
    let Some(shape) = geometry(input, site, false)? else {
        return Ok(None);
    };
    let target = convert_expression(to, site)?;
    if !matches!(target.data_type, SnowflakeType::Number { scale: 0, .. }) {
        return Ok(None);
    }
    let invalid = raised(&tagged_message(UNSUPPORTED_SRID, "Unsupported target SRID"));
    let sql = format!(
        "list_transform([row({shape},{})],lambda pair: CASE WHEN pair[1] IS NULL OR pair[2] IS NULL THEN NULL \
                 WHEN pair[1]['srid']=4326 AND pair[2] BETWEEN 100000 AND 2147483647 THEN CAST({invalid} AS VARCHAR) ELSE CAST({guard} AS VARCHAR) END)[1]",
        target.sql
    );
    Ok(Some(Emitted::new(sql, SnowflakeType::Varchar)))
}
