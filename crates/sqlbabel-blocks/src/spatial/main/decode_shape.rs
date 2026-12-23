//! Read a bounded shape with its reference system.

use crate::spatial::main::coordinates::coordinates;
use crate::spatial::main::detects_format::detects_format;
use crate::spatial::main::members::members;
use crate::spatial::main::outside_shape_domain::outside_shape_domain;
use crate::spatial::main::valid_member::valid_member;

use crate::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::{INVALID_GEOMETRY, INVALID_WKB, INVALID_WKT};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
/// Keep rectangles within one hemisphere. A single short arc may cross the antimeridian.
fn domain(single: &str, polygon: bool, allow_invalid: bool) -> String {
    let points = coordinates("g[1]");
    let shape = if polygon {
        let ring = if allow_invalid {
            "TRUE"
        } else {
            "list_bool_and(list_transform([1,2,3,4],lambda i: v[i][1]=v[i+1][1] OR v[i][2]=v[i+1][2]))"
        };
        format!(
            "CASE WHEN starts_with(g[1],'POLYGON') THEN v[1] = v[-1] AND list_unique(v) = 4 AND len(v) = 5 AND list_unique(list_transform(v,lambda xy: xy[1]))=2 AND list_unique(list_transform(v,lambda xy: xy[2]))=2 AND {ring} ELSE list_unique(v) = len(v) END"
        )
    } else {
        "list_unique(v) = len(v)".to_owned()
    };
    format!(
        "NOT regexp_matches(g[1], '-0[ ,)]') AND NOT regexp_matches(s, '[0-9][+-]|[.]|[0-9]E[+-]?[0-9]+[ ) ,]') AND regexp_full_match(g[1], '{single}') AND list_transform([{points}], lambda v: \
        list_bool_and(list_transform(v, lambda xy: abs(xy[1]) < IF(len(v)=2,180,81) AND abs(xy[2]) <= 80)) AND (len(v) <> 2 OR abs(v[1][1]-v[2][1]) <> 180) AND {shape})[1]"
    )
}

/// Decode only shapes whose coordinates and reference survive the round trip.
pub fn decode_shape(
    (input, srid, compatible): (&str, &str, &str),
    name: &str,
    geographic: bool,
    allow_invalid: bool,
) -> String {
    let binary = name.ends_with("WKB");
    let auto = detects_format(name);
    let unsupported = outside_shape_domain(geographic);
    let ewkt = r"^\s*(?:SRID=(\d+);)?([^;]*)$";
    let text_shape = format!("try_cast(regexp_extract(s,'{ewkt}',2) AS GEOMETRY)");
    let text_shape = if geographic {
        text_shape
    } else {
        format!(r"IF(regexp_matches(s,'\d[+-]'),NULL,{text_shape})")
    };
    let text_srid = format!("nullif(regexp_extract(s,'{ewkt}',1),'')::INT");
    let binary_srid =
        "('0x' || substr(s,17,2) || substr(s,15,2) || substr(s,13,2) || substr(s,11,2))::INT";
    let (shape, reference, failure) = if auto {
        (
            format!(
                r#"CASE WHEN regexp_full_match(s,'01010000(00|20[0-9A-F]{{8}})[0-9A-F]{{32}}') THEN try_cast(unhex(s) AS GEOMETRY)
            WHEN regexp_full_match(s,'\s*\{{\s*"type"\s*:\s*"Point"\s*,\s*"coordinates"\s*:\s*\[\s*(-?[0-9]+)\s*,\s*(-?[0-9]+)\s*\]\s*\}}\s*') AND json_valid(s) THEN try_cast('POINT(' || json_extract_string(s,'$.coordinates[0]') || ' ' || json_extract_string(s,'$.coordinates[1]') || ')' AS GEOMETRY)
            WHEN regexp_matches(s,'^[0-9A-F]+$|^\s*[\{{\[]') THEN {unsupported}
            ELSE {text_shape} END"#
            ),
            format!("IF(starts_with(s,'0101000020'),{binary_srid},{text_srid})"),
            INVALID_GEOMETRY,
        )
    } else if binary {
        let polygon = if allow_invalid {
            "|01030000000100000005000000[0-9A-F]{160}"
        } else {
            ""
        };
        (
            format!(
                "CASE WHEN regexp_full_match(s,'01010000(00|20[0-9A-F]{{8}})([0-9A-F]{{2}}){{0,16}}{polygon}') THEN try_cast(unhex(s) AS GEOMETRY) ELSE {unsupported} END"
            ),
            format!("CASE WHEN starts_with(s,'0101000020') THEN {binary_srid} END"),
            INVALID_WKB,
        )
    } else {
        (text_shape, text_srid, INVALID_WKT)
    };
    let malformed = match name {
        "TRY_TO_GEOMETRY" | "TRY_TO_GEOGRAPHY" => "NULL".to_owned(),
        _ => raised(&tagged_message(failure, "Error parsing geometry input")),
    };
    let coordinate = r"-?\d{1,12} -?\d{1,12}";
    let polygon = if allow_invalid {
        format!(r"|POLYGON\(\({coordinate}(,{coordinate}){{4}}\)\)")
    } else if auto {
        format!(r"|POLYGON\(\({coordinate}(,{coordinate}){{3,4}}\)\)")
    } else {
        String::new()
    };
    let single =
        format!(r"POINT\({coordinate}\)|LINESTRING\({coordinate}(,{coordinate})+\){polygon}");
    let domain = if geographic {
        domain(&single, !polygon.is_empty(), allow_invalid)
    } else if auto && !allow_invalid {
        let pieces = members("g[1]");
        let valid = valid_member();
        format!(
            r"(regexp_full_match(g[1], '{single}') OR (starts_with(g[1], 'GEOMETRYCOLLECTION(') AND list_bool_and(list_transform({pieces}, lambda w: regexp_full_match(w,'{single}'))) AND 'GEOMETRYCOLLECTION(' || array_to_string({pieces}, ',') || ')' = g[1])) AND list_bool_and(list_transform({pieces}, lambda w: {valid}))"
        )
    } else if !binary && !allow_invalid {
        format!(
            r"regexp_full_match(g[1], '{single}') AND (starts_with(g[1],'POINT') OR list_unique(regexp_extract_all(replace(g[1],'-0','0'),'-?\d+ -?\d+')) > 1)"
        )
    } else {
        format!("regexp_full_match(g[1], '{single}')")
    };
    let bad_srid = if geographic { " OR g[2] <> 4326" } else { "" };
    format!(
        "list_transform([{input}],lambda s: CASE WHEN s IS NULL THEN NULL ELSE \
         list_transform([row(replace(replace(({shape})::VARCHAR,' (','('),', ',','),{reference})],lambda g: \
         CASE WHEN g[1] IS NULL{bad_srid} THEN {malformed} WHEN {compatible}{domain} \
         THEN struct_pack(wkt := g[1], srid := {srid}) ELSE {unsupported} END)[1] END)[1]"
    )
}
