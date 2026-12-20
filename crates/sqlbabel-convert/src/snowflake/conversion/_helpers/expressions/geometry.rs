//! Keep the spatial reference alongside the shape: DuckDB discards it when reading EWKB.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::failures::constants::{
    INCOMPATIBLE_SRID, INVALID_GEOMETRY, INVALID_WKB, INVALID_WKT, INVALID_X_ARGUMENT,
    INVALID_Y_ARGUMENT, NOT_A_LINE, POINT_INDEX_OUT_OF_RANGE,
};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::main::missing::missing;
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

fn geography_constructor(name: &str) -> bool {
    matches!(
        name,
        "ST_MAKEPOINT"
            | "TO_GEOGRAPHY"
            | "TRY_TO_GEOGRAPHY"
            | "ST_GEOGRAPHYFROMWKT"
            | "ST_GEOGRAPHYFROMTEXT"
            | "ST_GEOGRAPHYFROMEWKT"
            | "ST_GEOGFROMWKT"
            | "ST_GEOGFROMTEXT"
            | "ST_GEOGFROMEWKT"
            | "ST_GEOGRAPHYFROMWKB"
            | "ST_GEOGRAPHYFROMEWKB"
            | "ST_GEOGFROMWKB"
            | "ST_GEOGFROMEWKB"
    )
}

pub(super) fn direct_geography(node: &Value) -> bool {
    matches!(node_kind(node), Some(("function", payload)) if geography_constructor(&call_name(payload)))
}

/// Only readers independent of the edge model may share the planar representation.
pub(crate) fn geometry_reader(
    name: &str,
    node: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if let Some(result) = super::spatial_simplify::read(name, node, site)? {
        return Ok(result);
    }
    if matches!(name, "ST_NPOINTS" | "ST_ASGEOJSON")
        && let Some(result) = super::spatial_counts::collection(name, node, site)?
    {
        return Ok(result);
    }
    if matches!(name, "ST_NPOINTS" | "ST_DIMENSION") {
        return super::spatial_counts::read(name, node, site)?.ok_or_else(|| {
            missing(
                construct.clone(),
                format!("{name} requires a supported shape"),
            )
        });
    }
    if let Some(result) = super::spatial_counts::line_property(name, node, site)? {
        return Ok(result);
    }
    if let Some(result) = super::spatial_readers::read(name, node, site)? {
        return Ok(result);
    }
    let neutral = matches!(
        name,
        "ST_ASWKT"
            | "ST_ASGEOJSON"
            | "ST_ASTEXT"
            | "ST_ASEWKT"
            | "ST_ASWKB"
            | "ST_ASBINARY"
            | "ST_ASEWKB"
            | "ST_SRID"
            | "ST_X"
            | "ST_Y"
            | "ST_ISVALID"
    );
    let spherical = !neutral && direct_geography(node);
    let sql = geometry(node, site, neutral || spherical)?.ok_or_else(|| match name {
        "ST_ASWKT" | "ST_SRID" => outside_conditions(
            construct.clone(),
            "expected a geometry constructor".to_owned(),
        ),
        _ => missing(
            construct.clone(),
            format!("no rule converts fn:{name} without a supported planar constructor"),
        ),
    })?;
    Ok(match name {
        "ST_ASGEOJSON" => {
            super::objects::semi_structured(format!("ST_AsGeoJSON(({sql})['wkt']::GEOMETRY)"))
        }
        "ST_ASWKT" | "ST_ASTEXT" => Emitted::new(format!("({sql})['wkt']"), SnowflakeType::Varchar),
        "ST_ASWKB" | "ST_ASBINARY" | "ST_ASEWKB" => point_bytes(&sql, matches!(name, "ST_ASEWKB")),
        "ST_ASEWKT" => Emitted::new(
            format!(
                "list_transform([{sql}], lambda g: 'SRID=' || g['srid'] || ';' || g['wkt'])[1]"
            ),
            SnowflakeType::Varchar,
        ),
        "ST_ISVALID" => Emitted::new(validity(&sql), SnowflakeType::Boolean),
        "ST_SRID" => Emitted::new(
            format!("CAST(({sql})['srid'] AS DECIMAL(38,0))"),
            SnowflakeType::Number {
                precision: MAX_PRECISION,
                scale: 0,
            },
        ),
        _ if spherical => super::geography::measure(name, &sql),
        _ => Emitted::new(measure(name, &sql), SnowflakeType::Float),
    })
}

/// EWKB sets the SRID flag in the type word and inserts the little-endian SRID before the coordinates.
fn point_bytes(sql: &str, extended: bool) -> Emitted {
    let unsupported = raised("Expected a point for binary output");
    let value = if extended {
        "list_transform([lpad(hex(g['srid']),8,'0')],lambda h: unhex('0101000020' || substr(h,7,2) || substr(h,5,2) || substr(h,3,2) || substr(h,1,2) || substr(hex(g['wkt']::GEOMETRY::BLOB),11)))[1]"
    } else {
        "g['wkt']::GEOMETRY::BLOB"
    };
    Emitted::new(
        format!(
            "list_transform([{sql}],lambda g: CASE WHEN g IS NULL THEN NULL WHEN starts_with(g['wkt'],'POINT(') THEN {value} ELSE {unsupported} END)[1]"
        ),
        SnowflakeType::Binary,
    )
}

/// Parse the integer coordinates of one normalized point, line or ring.
pub(super) fn coordinates(wkt: &str) -> String {
    format!(
        r"list_transform(regexp_extract_all({wkt}, '-?[0-9]+ -?[0-9]+'), lambda xy: string_split(xy, ' ')::HUGEINT[])"
    )
}

fn measure(name: &str, sql: &str) -> String {
    let unsupported = raised("Outside the supported planar geometry domain");
    let value = match name {
        "ST_X" | "ST_Y" => {
            let (axis, code) = match name { "ST_X" => (1, INVALID_X_ARGUMENT), _ => (2, INVALID_Y_ARGUMENT) };
            let unsupported = raised(&tagged_message(code, "Not a point"));
            format!("CASE WHEN starts_with(w, 'POINT(') THEN p[1][{axis}] ELSE {unsupported} END")
        }
        "ST_XMIN" | "ST_YMIN" | "ST_XMAX" | "ST_YMAX" => {
            let axis = match name { "ST_XMIN" | "ST_XMAX" => 1, _ => 2 };
            let op = match name { "ST_XMIN" | "ST_YMIN" => "min", _ => "max" };
            format!("list_{op}(list_transform(p, lambda v: v[{axis}]))")
        }
        "ST_AREA" => "CASE WHEN starts_with(w,'POLYGON(') THEN abs(list_sum(list_transform(range(1,len(p)), lambda i: p[i][1] * p[i+1][2] - p[i][2] * p[i+1][1])))/2 ELSE 0 END".to_owned(),
        _ => {
            let shape = match name { "ST_LENGTH" => "LINESTRING(", _ => "POLYGON(" };
            format!("CASE WHEN starts_with(w,'{shape}') THEN list_sum(list_transform(range(1,len(p)), lambda i: list_distance(p[i]::DOUBLE[],p[i+1]::DOUBLE[]))) ELSE 0 END")
        }
    };
    let points = coordinates("w");
    let read = format!("list_transform([{points}], lambda p: CAST(({value}) AS DOUBLE))[1]");
    match name {
        "ST_AREA" | "ST_LENGTH" | "ST_PERIMETER" => format!(
            "list_sum(list_transform({}, lambda w: CASE WHEN {} THEN {read} ELSE {unsupported} END))",
            members(&format!("({sql})['wkt']")),
            valid_member()
        ),
        _ => format!(
            "list_transform([({sql})['wkt']], lambda w: CASE WHEN w IS NULL THEN NULL ELSE {read} END)[1]"
        ),
    }
}

/// A flat collection contains no holes or nested collections, so each member ends at its last closing parenthesis.
fn members(wkt: &str) -> String {
    format!(
        r"regexp_extract_all({wkt}, '(POINT|LINESTRING)\([-0-9 ,]+\)|POLYGON\(\([-0-9 ,]+\)\)')"
    )
}

/// Only axis-aligned rectangles in cyclic vertex order may use bounding-box predicates.
pub(super) fn bounds(wkt: &str) -> String {
    let points = coordinates(wkt);
    let unsupported = raised("Expected a planar point or axis-aligned rectangle");
    format!(
        "list_transform([{points}], lambda p: CASE WHEN starts_with({wkt},'POINT(') OR (starts_with({wkt},'POLYGON(') AND len(p) = 5 AND p[1] = p[5] AND len(list_distinct(p)) = 4 AND \
        len(list_distinct(list_transform(p,lambda v: v[1]))) = 2 AND len(list_distinct(list_transform(p,lambda v: v[2]))) = 2 AND \
        list_bool_and(list_transform([1,2,3,4],lambda i: p[i][1] = p[i+1][1] OR p[i][2] = p[i+1][2]))) \
        THEN [least(p[1][1],p[-3][1]),least(p[1][2],p[-3][2]),greatest(p[1][1],p[-3][1]),greatest(p[1][2],p[-3][2])] ELSE {unsupported} END)[1]"
    )
}

pub(super) fn within_distance(
    (left, right): (&Value, &Value),
    radius: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let invalid = || {
        outside_conditions(
            construct.clone(),
            "expected two geography points and a nonnegative literal distance in metres".to_owned(),
        )
    };
    if !direct_geography(left) || !direct_geography(right) {
        return Err(invalid());
    }
    let radius = integer_literal(radius).ok_or_else(invalid)?;
    let distance = spatial_relation("ST_DISTANCE", (left, right), construct, site)?.sql;
    let guard = raised("Distance too close to the requested threshold");
    Ok(Emitted::new(
        format!(
            "list_transform([{distance}],lambda d: CASE WHEN d = 0 THEN TRUE WHEN abs(d - {radius}) < 1e-6 THEN {guard} ELSE d < {radius} END)[1]"
        ),
        SnowflakeType::Boolean,
    ))
}

pub(crate) fn spatial_relation(
    name: &str,
    (left, right): (&Value, &Value),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if matches!(name, "ST_MAKELINE") {
        return super::spatial_counts::incompatible_line(left, right, site)?.ok_or_else(|| {
            missing(
                construct.clone(),
                "a raw line requires incompatible planar references".to_owned(),
            )
        });
    }
    if matches!(name, "ST_CONTAINS")
        && let Some(result) = super::spatial_readers::cell_contains(left, right, site)?
    {
        return Ok(result);
    }
    let unsupported = || {
        missing(
            construct.clone(),
            format!("no rule converts fn:{name} without two supported planar constructors"),
        )
    };
    let spherical = direct_geography(left) && direct_geography(right);
    if matches!(name, "ST_HAUSDORFFDISTANCE") {
        let _rule = site.context.log.rule(GEOMETRY_READER);
        let text = |node| {
            let Some([arg]) = super::temporal_functions::builtin(node, "TO_GEOGRAPHY", site) else {
                return Err(unsupported());
            };
            let value = convert_expression(arg, site)?;
            if !matches!(value.data_type, SnowflakeType::Varchar) {
                return Err(unsupported());
            }
            Ok(value.sql)
        };
        return Ok(super::geography::hausdorff(&text(left)?, &text(right)?));
    }
    let left = geometry(left, site, spherical)?.ok_or_else(unsupported)?;
    let right = geometry(right, site, spherical)?.ok_or_else(unsupported)?;
    let (left, right) = match name {
        "ST_WITHIN" | "ST_COVEREDBY" => (right, left),
        _ => (left, right),
    };
    if spherical {
        return Ok(super::geography::relation(name, &left, &right));
    }
    let mismatch = raised(&tagged_message(INCOMPATIBLE_SRID, "Incompatible SRID"));
    let guard = raised("Expected two distinct planar points");
    let (value,kind) = match name {
        "ST_DISTANCE" => ("sqrt(pow(greatest(0,a[1] - b[3],b[1] - a[3]),2) + pow(greatest(0,a[2] - b[4],b[2] - a[4]),2))".to_owned(),SnowflakeType::Float),
        "ST_AZIMUTH" => (format!("CASE WHEN a[1] = a[3] AND b[1] = b[3] AND a <> b THEN atan2(b[1] - a[1],b[2] - a[2]) + IF(b[1] < a[1],2*pi(),0) ELSE {guard} END"),SnowflakeType::Float),
        "ST_CONTAINS" | "ST_WITHIN" => ("CASE WHEN a[1] <> a[3] AND b[1] = b[3] THEN b[1] > a[1] AND b[1] < a[3] AND b[2] > a[2] AND b[2] < a[4] ELSE a[1] <= b[1] AND a[2] <= b[2] AND b[3] <= a[3] AND b[4] <= a[4] END".to_owned(),SnowflakeType::Boolean),
        "ST_COVERS" | "ST_COVEREDBY" => ("a[1] <= b[1] AND a[2] <= b[2] AND b[3] <= a[3] AND b[4] <= a[4]".to_owned(),SnowflakeType::Boolean),
        _ => { let invert = match name { "ST_INTERSECTS" => "NOT", _ => "" };
            (format!("{invert} (a[1] > b[3] OR b[1] > a[3] OR a[2] > b[4] OR b[2] > a[4])"),SnowflakeType::Boolean) }
    };
    let a = bounds("pair[1]['wkt']");
    let b = bounds("pair[2]['wkt']");
    Ok(Emitted::new(
        format!(
            "list_transform([row({left},{right})], lambda pair: CASE WHEN pair[1] IS NULL OR pair[2] IS NULL THEN NULL WHEN pair[1]['srid'] <> pair[2]['srid'] THEN {mismatch} ELSE list_transform([{a}], lambda a: list_transform([{b}],lambda b: {value})[1])[1] END)[1]"
        ),
        kind,
    ))
}

/// A quadrilateral with no collinear triple crosses exactly when two of its four turns go left.
fn validity(sql: &str) -> String {
    let shape = valid_member();
    format!(
        "list_bool_and(list_transform({}, lambda w: {shape}))",
        members(&format!("({sql})['wkt']"))
    )
}

pub(super) fn valid_member() -> String {
    let unsupported = raised("Outside the supported planar geometry domain");
    let points = coordinates("w");
    format!(
        "list_transform([{points}], lambda p: CASE \
         WHEN starts_with(w, 'POINT(') THEN TRUE \
         WHEN starts_with(w, 'LINESTRING(') THEN CASE WHEN len(list_distinct(p)) > 1 THEN TRUE ELSE {unsupported} END \
         WHEN p[1] <> p[-1] THEN {unsupported} ELSE \
         list_transform([list_transform(range(1,len(p)), lambda i: sign(\
         (p[i+1][1] - p[i][1])*(p[i % (len(p)-1)+2][2] - p[i][2]) - \
         (p[i+1][2] - p[i][2])*(p[i % (len(p)-1)+2][1] - p[i][1])))], lambda turns: \
         CASE WHEN list_contains(turns, 0) THEN {unsupported} ELSE list_sum(turns) <> 0 END)[1] END)[1]"
    )
}

/// Only scalar readers and NULL checks may consume this private pair.
pub(crate) fn geometry(
    node: &Value,
    site: Site<'_>,
    allow_geography: bool,
) -> Result<Option<String>, Refusal> {
    let Some(("function", payload)) = node_kind(node) else {
        return Ok(None);
    };
    let name = call_name(payload);
    let geographic = geography_constructor(&name);
    let binary = match name.as_str() {
        _ if geographic && !allow_geography => return Ok(None),
        _ if geographic => name.ends_with("WKB"),
        "ST_STARTPOINT" | "ST_ENDPOINT" | "ST_POINTN" => false,
        "ST_MAKEGEOMPOINT"
        | "ST_SETSRID"
        | "TO_GEOMETRY"
        | "TRY_TO_GEOMETRY"
        | "ST_GEOMETRYFROMWKT"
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
            "expected WKT or WKB, an optional nonnegative literal SRID and optional TRUE for allow_invalid".to_owned(),
        )
    };
    let args = list(payload, "args");
    match (name.as_str(), args) {
        ("ST_STARTPOINT" | "ST_ENDPOINT" | "ST_POINTN", _) => {
            let (shape, index) = match (name.as_str(), args) {
                ("ST_STARTPOINT", [shape]) => (shape, 1),
                ("ST_ENDPOINT", [shape]) => (shape, -1),
                ("ST_POINTN", [shape, n]) => (shape, {
                    let invalid_index = || {
                        outside_conditions(
                            construct.clone(),
                            "expected a nonzero integer point index".to_owned(),
                        )
                    };
                    let index = super::casts::number_literal_text(n)
                        .ok_or_else(invalid_index)?
                        .parse::<i32>()
                        .map_err(|_| invalid_index())?;
                    if index == 0 {
                        return Err(invalid_index());
                    }
                    index
                }),
                _ => return Ok(None),
            };
            let Some(shape) = geometry(shape, site, allow_geography)? else {
                return Ok(None);
            };
            let wrong = raised(&tagged_message(NOT_A_LINE, "Expected a line string"));
            let missing = raised(&tagged_message(
                POINT_INDEX_OUT_OF_RANGE,
                "Point index out of bounds",
            ));
            return Ok(Some(format!(
                "list_transform([{shape}], lambda g: CASE WHEN g IS NULL THEN NULL WHEN NOT starts_with(g['wkt'],'LINESTRING(') THEN {wrong} ELSE list_transform([regexp_extract_all(g['wkt'],'-?[0-9]+ -?[0-9]+')[{index}]], lambda xy: CASE WHEN xy IS NULL THEN {missing} ELSE struct_pack(wkt := 'POINT(' || xy || ')', srid := g['srid']) END)[1] END)[1]"
            )));
        }
        ("ST_SETSRID", [shape, id]) => {
            let Some(shape) = geometry(shape, site, false)? else {
                return Ok(None);
            };
            let id =
                i32::try_from(integer_literal(id).ok_or_else(invalid)?).map_err(|_| invalid())?;
            return Ok(Some(format!(
                "list_transform([{shape}], lambda g: CASE WHEN g IS NOT NULL THEN struct_pack(wkt := g['wkt'], srid := {id}) END)[1]"
            )));
        }
        ("ST_MAKEGEOMPOINT" | "ST_MAKEPOINT", [x, y]) => {
            let unsupported = outside_shape_domain(geographic);
            let number = |v| {
                let n = convert_expression(v, site)?;
                match n.data_type {
                    SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Float => Ok(n.sql),
                    _ => Err(invalid()),
                }
            };
            let (x, y) = (number(x)?, number(y)?);
            let (domain, srid) = if geographic {
                (
                    "list_bool_and(list_transform([pt[1],pt[2]],lambda n: abs(n) < 81 AND n = trunc(n) AND (n <> 0 OR NOT signbit(n))))",
                    4326,
                )
            } else {
                (
                    "pt[1] = trunc(pt[1]) AND pt[2] = trunc(pt[2]) AND abs(pt[1]) < 1e12 AND abs(pt[2]) < 1e12",
                    0,
                )
            };
            return Ok(Some(format!(
                "list_transform([row({x},{y})],lambda pt: CASE WHEN pt[1] IS NULL OR pt[2] IS NULL THEN NULL WHEN {domain} THEN struct_pack(wkt := 'POINT(' || pt[1]::BIGINT || ' ' || pt[2]::BIGINT || ')', srid := {srid}) ELSE {unsupported} END)[1]"
            )));
        }
        ("ST_MAKEGEOMPOINT" | "ST_MAKEPOINT" | "ST_SETSRID", _) => return Err(invalid()),
        _ => {}
    }
    let (args, allow_invalid) = match args {
        [rest @ .., flag] if flag["boolean"]["value"] == true => (rest, true),
        _ => (args, false),
    };
    let (input, srid, compatible) = match args {
        [value] if geographic => (value, "4326".to_owned(), String::new()),
        [value] => (value, "coalesce(g[2],0)".to_owned(), String::new()),
        _ if geographic => return Ok(None),
        [value, id] => {
            let id =
                i32::try_from(integer_literal(id).ok_or_else(invalid)?).map_err(|_| invalid())?;
            (
                value,
                id.to_string(),
                format!("coalesce(g[2],{id}) = {id} AND "),
            )
        }
        _ => return Err(invalid()),
    };
    let auto = detects_format(&name);
    let other_shape = if geographic {
        matches!(node_kind(input), Some(("function", payload)) if matches!(call_name(payload).as_str(), "TO_GEOMETRY" | "TRY_TO_GEOMETRY"))
    } else {
        direct_geography(input)
    };
    if auto
        && args.len() == 1
        && !allow_invalid
        && other_shape
        && let Some(shape) = geometry(input, site, true)?
    {
        let guard = outside_shape_domain(geographic);
        return Ok(Some(format!(
            "list_transform([{shape}],lambda g: CASE WHEN g IS NULL THEN NULL WHEN g['srid'] = 4326 AND regexp_full_match(g['wkt'],'POINT[(]-?([0-9]|[1-7][0-9]|80) -?([0-9]|[1-7][0-9]|80)[)]') AND NOT contains(g['wkt'],'-0') THEN g ELSE {guard} END)[1]"
        )));
    }
    let value = convert_expression(input, site)?;
    let input = match value.data_type {
        SnowflakeType::Varchar if auto => format!(
            r"list_transform([{}], lambda raw: IF(regexp_matches(raw, '^\s*[\{{\[]'), raw, upper(raw)))[1]",
            value.sql
        ),
        SnowflakeType::Varchar => format!("upper({})", value.sql),
        SnowflakeType::Binary if binary || auto => format!("hex({})", value.sql),
        SnowflakeType::SemiStructured if geographic && auto => {
            let guard = outside_shape_domain(true);
            format!(
                "list_transform([{}],lambda j: CASE WHEN j IS NULL THEN NULL WHEN json_type(j) = 'OBJECT' THEN j::VARCHAR ELSE {guard} END)[1]",
                value.sql
            )
        }
        _ => return Err(invalid()),
    };
    Ok(Some(decode_shape(
        (&input, &srid, &compatible),
        &name,
        geographic,
        allow_invalid,
    )))
}

fn outside_shape_domain(geographic: bool) -> String {
    raised(if geographic {
        "Outside the supported geography domain"
    } else {
        "Outside the supported planar geometry domain"
    })
}

fn detects_format(name: &str) -> bool {
    matches!(
        name,
        "TO_GEOMETRY" | "TRY_TO_GEOMETRY" | "TO_GEOGRAPHY" | "TRY_TO_GEOGRAPHY"
    )
}

/// Decode only shapes whose coordinates and reference survive the round trip.
fn decode_shape(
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
        super::geography::domain(&single, !polygon.is_empty(), allow_invalid)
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
