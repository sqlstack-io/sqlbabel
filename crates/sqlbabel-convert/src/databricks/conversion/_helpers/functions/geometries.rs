//! GEOMETRY and GEOGRAPHY read from and written as WKT, WKB and GeoJSON, with DuckDB's core GEOMETRY, for the shapes the recordings show.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::constants::{
    COORDINATE_DIGITS, COORDINATE_TEXT_ERROR, GEOGRAPHY_RANGE_ERROR, GEOGRAPHY_SRID,
    GEOJSON_REJECTED, GEOMETRY_BOUND, UNRECORDED_COORDINATE, UNRECORDED_SHAPE_ERROR, WKB_REJECTED,
    WKT_REJECTED,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted, Literal};

/// The lambda parameter a conversion binds the text or bytes it reads to.
const SOURCE_BOUND: &str = "geo_source";
/// The lambda parameter a coordinate check binds each coordinate's text to.
const COORDINATE_BOUND: &str = "geo_coordinate";
/// The lambda parameter a coordinate check binds each coordinate's position to.
const POSITION_BOUND: &str = "geo_position";
/// The words that begin a WKT or EWKT shape; text beginning with none of them is no shape to any reading.
const WKT_WORDS: &str = "POINT|LINESTRING|POLYGON|MULTI|GEOMETRY|CIRCULARSTRING|COMPOUNDCURVE|CURVE|SURFACE|POLYHEDRALSURFACE|TIN|TRIANGLE|SRID";

/// The EWKT prefix of the SRIDs a GEOMETRY(ANY) read from text is recorded with, capturing the SRID; text with another prefix reads as no recorded shape.
const EWKT_PREFIX: &str = "^SRID=(4326|3857);";
/// The EWKT prefix a GEOGRAPHY read from text is recorded with: its only SRID, WGS 84.
const GEOGRAPHY_EWKT_PREFIX: &str = "^SRID=4326;";
/// The lambda parameter ST_SETSRID binds its evaluated shape to.
const SRID_SHAPE_BOUND: &str = "geo_srid_shape";
/// The SRIDs the recordings show a GEOMETRY taking from an SRID argument; another SRID raises, as no recording shows whether Databricks accepts it.
const RECORDED_SRIDS: [u32; 3] = [0, 3857, 4326];
/// A number as DuckDB writes it in WKT or GeoJSON.
const DUCKDB_NUMBER: &str = r"-?[0-9][0-9.]*(e[-+]?[0-9]+)?";
/// A number in WKT or GeoJSON text a reading takes, after letter case is folded.
const READ_NUMBER: &str = r"-?([0-9]+\.?[0-9]*|\.[0-9]+)([eE][-+]?[0-9]+)?";
/// A coordinate DuckDB's WKT writes as Databricks does: zero, a decimal of exponent -4 to 5, or scientific notation of exponent 16 or more, or -5 or less.
const SAME_COORDINATE: &str = r"-?0|-?[1-9][0-9]{0,5}(\.[0-9]+)?|-?0\.0{0,3}[1-9][0-9]*|-?[0-9](\.[0-9]+)?e(\+(1[6-9]|[2-9][0-9]|[1-9][0-9]{2})|-(0[5-9]|[1-9][0-9]|[1-9][0-9]{2}))";
/// A coordinate of exponent 6 to 15, which DuckDB writes as a decimal and Databricks in scientific notation.
const SCIENTIFIC_COORDINATE: &str = r"-?[1-9][0-9]{6,15}(\.[0-9]+)?";
/// The GeoJSON members besides `type` and `coordinates` whose reading no recording shows.
const UNREAD_MEMBERS: &str = "['bbox', 'crs', 'geometries', 'properties', 'geometry', 'features']";
/// The GeoJSON members besides `type` and `coordinates` whose reading no recording shows for ST_GEOMFROMGEOJSON, which the recordings show reading past a `bbox`, a `crs` and `properties`.
const GEOMETRY_UNREAD_MEMBERS: &str = "['geometries', 'geometry', 'features']";
/// The GeoJSON `crs` member the recordings show Databricks reading past: EPSG:4326 by name.
const GEOJSON_CRS: &str = r#"{"type":"name","properties":{"name":"EPSG:4326"}}"#;
/// A coordinate DuckDB's WKT writes whose GeoJSON reading no recording shows: NaN, infinite or negative zero.
const GEOJSON_UNRECORDED_COORDINATE: &str = "nan|inf|^-0$";
/// The lambda parameter a coordinate rewrite binds DuckDB's text of one number to.
const NUMBER_BOUND: &str = "geo_number";
/// The lambda parameter a coordinate rewrite binds a number's significant digits to.
const DIGITS_BOUND: &str = "geo_digits";
/// The lambda parameter text written with Databricks numbers binds the rewritten numbers to.
const NUMBERS_BOUND: &str = "geo_numbers";
/// The lambda parameters text written with Databricks numbers binds each text between numbers, and its position, to.
const PART_BOUND: (&str, &str) = ("geo_part", "geo_index");
/// The lambda parameter a layout binds a shape's WKT to.
const TEXT_BOUND: &str = "geo_text";
/// The lambda parameter a ring check binds each ring's points to.
const RING_BOUND: &str = "geo_ring";

/// How a WKT reader takes text, as the recordings show each one taking it.
#[derive(Clone, Copy)]
enum Reading {
    /// ST_GEOGFROMTEXT and TO_GEOGRAPHY: a recorded shape's own text, up to spaces around parentheses and commas.
    Geography,
    /// TO_GEOMETRY: as a GEOGRAPHY reading, and up to letter case and runs of spaces, as the recordings show Databricks reading `point ( 1   2 )`.
    Geometry,
    /// ST_GEOMFROMTEXT and ST_GEOMFROMWKT: as a GEOMETRY reading, also of the shapes whose text the recordings show, with coordinates compared by value, as they show Databricks reading `1e20`.
    GeometryText,
}

/// The rewrite of the geometry function `name`, `None` when none handles it.
pub(crate) fn geometry_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "ST_GEOMFROMTEXT" | "ST_GEOMFROMWKT" => |values| match values {
            [text, srid] => with_srid(
                &from_wkt(
                    std::slice::from_ref(text),
                    DatabricksType::Geometry(Some(0)),
                )?,
                srid,
                false,
            ),
            _ => from_wkt(values, DatabricksType::Geometry(Some(0))),
        },
        "ST_GEOGFROMTEXT" | "ST_GEOGFROMWKT" => {
            |values| from_wkt(values, DatabricksType::Geography(Some(GEOGRAPHY_SRID)))
        }
        "ST_GEOMFROMWKB" => |values| match values {
            [bytes, srid] => with_srid(
                &from_wkb(
                    std::slice::from_ref(bytes),
                    DatabricksType::Geometry(Some(0)),
                )?,
                srid,
                false,
            ),
            _ => from_wkb(values, DatabricksType::Geometry(Some(0))),
        },
        "ST_SETSRID" => |values| match values {
            [shape, srid] if matches!(shape.data_type, DatabricksType::Geometry(_)) => {
                with_srid(shape, srid, true)
            }
            _ => None,
        },
        "ST_GEOGFROMWKB" => {
            |values| from_wkb(values, DatabricksType::Geography(Some(GEOGRAPHY_SRID)))
        }
        "ST_GEOMFROMGEOJSON" => {
            |values| from_geojson(values, DatabricksType::Geometry(Some(GEOGRAPHY_SRID)))
        }
        "ST_GEOGFROMGEOJSON" => {
            |values| from_geojson(values, DatabricksType::Geography(Some(GEOGRAPHY_SRID)))
        }
        "TO_GEOMETRY" => |values| to_geometry(values, false, DatabricksType::Geometry(None)),
        "TRY_TO_GEOMETRY" => |values| to_geometry(values, true, DatabricksType::Geometry(None)),
        "TO_GEOGRAPHY" => |values| to_geometry(values, false, DatabricksType::Geography(None)),
        "TRY_TO_GEOGRAPHY" => |values| to_geometry(values, true, DatabricksType::Geography(None)),
        "ST_ASTEXT" | "ST_ASWKT" => as_text,
        "ST_ASBINARY" | "ST_ASWKB" => as_wkb,
        "ST_ASGEOJSON" => as_geojson,
        "ST_SRID" => srid,
        _ => return None,
    };
    Some(rewrite)
}

/// `ST_GEOMFROMTEXT(s)` or `ST_GEOGFROMTEXT(s)`: the shape the WKT `s` writes, typed `shape_type`.
fn from_wkt(values: &[Emitted], shape_type: DatabricksType) -> Option<Emitted> {
    let [text] = values else { return None };
    if text.data_type != DatabricksType::String {
        return None;
    }
    let s = SOURCE_BOUND;
    let shape = format!("TRY_CAST({s} AS GEOMETRY)");
    let reading = match shape_type {
        DatabricksType::Geometry(_) => Reading::GeometryText,
        _ => Reading::Geography,
    };
    Some(read(
        &text.sql,
        (&wkt_rejected(s), &rejected(WKT_REJECTED)),
        &format!(
            "(CASE WHEN {} THEN {} ELSE {} END)",
            wkt_read(s, &shape, reading),
            wkt_in_range(&shape, &shape_type),
            raise(UNRECORDED_SHAPE_ERROR)
        ),
        shape_type,
    ))
}

/// `ST_GEOMFROMWKB(b)` or `ST_GEOGFROMWKB(b)`: the shape the WKB bytes `b` write, typed `shape_type`; a STRING is read as its UTF-8 bytes, as Databricks casts it.
fn from_wkb(values: &[Emitted], shape_type: DatabricksType) -> Option<Emitted> {
    let [bytes] = values else { return None };
    let bytes = match bytes.data_type {
        DatabricksType::Binary => bytes.sql.clone(),
        DatabricksType::String => format!("encode({})", bytes.sql),
        _ => return None,
    };
    let s = SOURCE_BOUND;
    let shape = format!("TRY(ST_GeomFromWKB({s}))");
    Some(read(
        &bytes,
        (&wkb_rejected(s), &rejected(WKB_REJECTED)),
        &format!(
            "(CASE WHEN {} THEN {} ELSE {} END)",
            wkb_read(s, &shape, matches!(shape_type, DatabricksType::Geometry(_))),
            in_range(&shape, &shape_type),
            raise(UNRECORDED_SHAPE_ERROR)
        ),
        shape_type,
    ))
}

/// `ST_GEOMFROMGEOJSON(s)` or `ST_GEOGFROMGEOJSON(s)`: the shape the GeoJSON `s` writes, typed `shape_type`; ST_GEOMFROMGEOJSON also rejects the Points the recordings show it rejecting.
fn from_geojson(values: &[Emitted], shape_type: DatabricksType) -> Option<Emitted> {
    let [text] = values else { return None };
    if text.data_type != DatabricksType::String {
        return None;
    }
    let s = SOURCE_BOUND;
    let shape = format!("TRY(ST_GeomFromGeoJSON({s}))");
    let widened = matches!(shape_type, DatabricksType::Geometry(_));
    let rejected_when = match widened {
        true => format!("({} OR {})", geojson_rejected(s), geojson_point_rejected(s)),
        false => geojson_rejected(s),
    };
    Some(read(
        &text.sql,
        (&rejected_when, &rejected(GEOJSON_REJECTED)),
        &format!(
            "(CASE WHEN {} THEN {} ELSE {} END)",
            geojson_read(s, &shape, widened),
            in_range(&shape, &shape_type),
            raise(UNRECORDED_SHAPE_ERROR)
        ),
        shape_type,
    ))
}

/// `TO_GEOMETRY(x)`, `TO_GEOGRAPHY(x)` and their TRY_ forms: WKT or GeoJSON text, or WKB bytes, typed `shape_type`; a TRY_ form gives NULL for what no reading takes, such as text that is no GeoJSON and whose parentheses do not balance.
fn to_geometry(values: &[Emitted], try_read: bool, shape_type: DatabricksType) -> Option<Emitted> {
    let [value] = values else { return None };
    let s = SOURCE_BOUND;
    let any_geometry = shape_type == DatabricksType::Geometry(None);
    let reading = match any_geometry {
        true => Reading::Geometry,
        false => Reading::Geography,
    };
    let text = match any_geometry {
        true => format!("regexp_replace({s}, '{EWKT_PREFIX}', '')"),
        false => format!("regexp_replace({s}, '{GEOGRAPHY_EWKT_PREFIX}', '')"),
    };
    let wkt = format!("TRY_CAST({text} AS GEOMETRY)");
    let (rejected_when, message, accepted) = match value.data_type {
        DatabricksType::String => {
            let geojson = format!("TRY(ST_GeomFromGeoJSON({s}))");
            let unbalanced = match try_read {
                true => format!(" OR ({} AND {})", unbalanced(s), geojson_rejected(s)),
                false => String::new(),
            };
            (
                format!(
                    "(({} AND {}){unbalanced})",
                    wkt_rejected(s),
                    geojson_rejected(s)
                ),
                WKT_REJECTED,
                format!(
                    "(CASE WHEN {} THEN {} WHEN {} THEN {} ELSE {} END)",
                    wkt_read(&text, &wkt, reading),
                    in_range(&wkt, &shape_type),
                    geojson_read(s, &geojson, false),
                    in_range(&geojson, &shape_type),
                    raise(UNRECORDED_SHAPE_ERROR)
                ),
            )
        }
        DatabricksType::Binary => {
            let wkb = format!("TRY(ST_GeomFromWKB({s}))");
            (
                wkb_rejected(s),
                WKB_REJECTED,
                format!(
                    "(CASE WHEN {} THEN {} ELSE {} END)",
                    wkb_read(s, &wkb, any_geometry),
                    in_range(&wkb, &shape_type),
                    raise(UNRECORDED_SHAPE_ERROR)
                ),
            )
        }
        _ => return None,
    };
    let refusal = match try_read {
        true => "CAST(NULL AS GEOMETRY)".to_owned(),
        false => rejected(message),
    };
    let srid = match value.data_type {
        DatabricksType::String => format!(
            "list_transform([{}], lambda {s}: CASE WHEN regexp_matches({s}, '{EWKT_PREFIX}') \
             THEN CAST(regexp_extract({s}, '{EWKT_PREFIX}', 1) AS INTEGER) WHEN {} THEN 0 \
             ELSE {GEOGRAPHY_SRID} END)[1]",
            value.sql,
            wkt_read(&text, &wkt, Reading::Geometry)
        ),
        _ => "0".to_owned(),
    };
    Some(Emitted {
        srid: any_geometry.then_some(srid),
        ..read(
            &value.sql,
            (&rejected_when, &refusal),
            &accepted,
            shape_type,
        )
    })
}

/// The GEOMETRY `shape` with the SRID `srid`, an INT: a GEOMETRY(srid) for a recorded SRID written as a literal, else a GEOMETRY(ANY) holding the SRID, NULL where `srid` is NULL and raising for an SRID no recording shows. Where `shape_first`, as for ST_SETSRID, whose shape argument Databricks evaluates before it, the shape is evaluated even when `srid` is NULL, so a shape that raises still raises.
fn with_srid(shape: &Emitted, srid: &Emitted, shape_first: bool) -> Option<Emitted> {
    if srid.data_type != DatabricksType::Int {
        return None;
    }
    if let Some(Literal::Number(digits)) = &srid.literal {
        let srid = RECORDED_SRIDS
            .into_iter()
            .find(|srid| srid.to_string() == *digits)?;
        return Some(typed(
            shape.sql.clone(),
            DatabricksType::Geometry(Some(srid)),
        ));
    }
    let recorded = RECORDED_SRIDS.map(|srid| srid.to_string()).join(", ");
    let s = &srid.sql;
    let checked = |shape: &str| {
        format!(
            "CASE WHEN {shape} IS NULL OR {s} IS NULL THEN CAST(NULL AS GEOMETRY) WHEN {s} NOT IN ({recorded}) \
             THEN {} ELSE {shape} END",
            raise(UNRECORDED_SHAPE_ERROR)
        )
    };
    let sql = match shape_first {
        true => format!(
            "list_transform([{}], lambda {SRID_SHAPE_BOUND}: {})[1]",
            shape.sql,
            checked(SRID_SHAPE_BOUND)
        ),
        false => format!(
            "(CASE WHEN {s} IS NULL THEN CAST(NULL AS GEOMETRY) ELSE ({}) END)",
            checked(&shape.sql)
        ),
    };
    Some(Emitted {
        srid: Some(s.clone()),
        ..typed(sql, DatabricksType::Geometry(None))
    })
}

/// `ST_ASTEXT(g)` or `ST_ASWKT(g)`: the shape's WKT as Databricks writes it, for a shape whose text the recordings show, raising for a coordinate whose text no recording shows.
fn as_text(values: &[Emitted]) -> Option<Emitted> {
    let [shape] = values else { return None };
    shape.data_type.is_shape().then(|| {
        let g = GEOMETRY_BOUND;
        let text = format!("ST_AsText({g})");
        written(
            shape,
            &databricks_numbers(&layout(&text), &text),
            &recorded_text(g),
            DatabricksType::String,
        )
    })
}

/// A GEOGRAPHY result column as Databricks returns it: `SRID=4326;` and the shape's WKT as ST_ASTEXT writes it, for whole-number coordinates of a recorded shape only, raising otherwise.
pub(crate) fn geography_result(sql: &str) -> String {
    written(
        &typed(
            sql.to_owned(),
            DatabricksType::Geography(Some(GEOGRAPHY_SRID)),
        ),
        &format!(
            "'SRID={GEOGRAPHY_SRID};' || {}",
            spaced(&format!("ST_AsText({GEOMETRY_BOUND})"))
        ),
        &written_alike(GEOMETRY_BOUND),
        DatabricksType::String,
    )
    .sql
}

/// The WKT `text` of a recorded shape as Databricks writes it: without a space before a parenthesis or after a comma.
fn spaced(text: &str) -> String {
    format!("replace(replace({text}, ', ', ','), ' (', '(')")
}

/// The WKT `text` DuckDB writes laid out as Databricks writes it, its numbers as DuckDB writes them: without a space after a comma or between a shape's name and its parenthesis, which stays after Z, and each point of a MULTIPOINT in its own parentheses but an empty one.
fn layout(text: &str) -> String {
    let t = TEXT_BOUND;
    format!(
        "list_transform([regexp_replace(replace({text}, ', ', ','), \
         '(POINT|LINESTRING|POLYGON|MULTIPOINT|GEOMETRYCOLLECTION) \\(', '\\1(', 'g')], lambda {t}: \
         CASE WHEN starts_with({t}, 'MULTIPOINT(') \
         THEN replace('MULTIPOINT((' || replace(substr({t}, 12, length({t}) - 12), ',', '),(') || '))', '(EMPTY)', 'EMPTY') \
         ELSE {t} END)[1]"
    )
}

/// The text `text` with each of its numbers replaced by Databricks's text of the coordinate at the same place in the WKT `wkt`, which lists the same coordinates in the same order.
fn databricks_numbers(text: &str, wkt: &str) -> String {
    let (numbers, n) = (NUMBERS_BOUND, NUMBER_BOUND);
    let (part, index) = PART_BOUND;
    format!(
        "list_transform([list_transform(regexp_extract_all({wkt}, '{DUCKDB_NUMBER}'), lambda {n}: {})], \
         lambda {numbers}: array_to_string(list_transform(regexp_split_to_array({text}, '{DUCKDB_NUMBER}'), \
         lambda {part}, {index}: {part} || coalesce({numbers}[{index}], '')), ''))[1]",
        databricks_number(n)
    )
}

/// Databricks's text of the coordinate DuckDB's WKT writes as `n`: the same where they agree, scientific notation with a two-digit exponent for an exponent of 6 to 15, and a raise for any other text, whose form no recording shows.
fn databricks_number(n: &str) -> String {
    let d = DIGITS_BOUND;
    format!(
        "CASE WHEN regexp_full_match({n}, '{SAME_COORDINATE}') THEN {n} \
         WHEN regexp_full_match({n}, '{SCIENTIFIC_COORDINATE}') \
         THEN list_transform([rtrim(replace(replace({n}, '-', ''), '.', ''), '0')], lambda {d}: \
         (CASE WHEN starts_with({n}, '-') THEN '-' ELSE '' END) || left({d}, 1) \
         || (CASE WHEN length({d}) > 1 THEN '.' || substr({d}, 2) ELSE '' END) \
         || 'e+' || lpad(CAST(length(regexp_extract({n}, '[0-9]+')) - 1 AS VARCHAR), 2, '0'))[1] \
         ELSE CAST(error('{COORDINATE_TEXT_ERROR}') AS VARCHAR) END"
    )
}

/// Whether Databricks writes `shape` as DuckDB does once spaced alike: a recorded shape of whole-number coordinates.
fn written_alike(shape: &str) -> String {
    format!("({} AND {})", recorded(shape), whole_coordinates(shape))
}

/// `ST_ASBINARY(g)` or `ST_ASWKB(g)`: the shape's little-endian WKB.
fn as_wkb(values: &[Emitted]) -> Option<Emitted> {
    let [shape] = values else { return None };
    shape.data_type.is_shape().then(|| {
        written(
            shape,
            &format!("ST_AsWKB({GEOMETRY_BOUND})"),
            &recorded(GEOMETRY_BOUND),
            DatabricksType::Binary,
        )
    })
}

/// `ST_ASGEOJSON(g)`: the shape's GeoJSON as Databricks writes it, DuckDB's with each number written as Databricks writes the coordinate, for a shape whose text the recordings show.
fn as_geojson(values: &[Emitted]) -> Option<Emitted> {
    let [shape] = values else { return None };
    shape.data_type.is_shape().then(|| {
        let g = GEOMETRY_BOUND;
        written(
            shape,
            &databricks_numbers(&geojson_text(g), &format!("ST_AsText({g})")),
            &recorded_text(g),
            DatabricksType::String,
        )
    })
}

/// The GeoJSON DuckDB writes for `shape`, but for a MULTIPOINT holding an empty point, which DuckDB drops and Databricks writes as `[]`: that one built from its WKT, numbers as DuckDB's WKT writes them.
fn geojson_text(shape: &str) -> String {
    let (text, p) = (format!("ST_AsText({shape})"), TEXT_BOUND);
    format!(
        "(CASE WHEN regexp_matches({text}, '^MULTIPOINT \\(.*EMPTY') \
         THEN '{{\"type\":\"MultiPoint\",\"coordinates\":[' || array_to_string(list_transform(\
         string_split(substr({text}, 13, length({text}) - 13), ', '), lambda {p}: \
         CASE WHEN {p} = 'EMPTY' THEN '[]' ELSE '[' || replace({p}, ' ', ',') || ']' END), ',') || ']}}' \
         ELSE CAST(ST_AsGeoJSON({shape}) AS VARCHAR) END)"
    )
}

/// `ST_SRID(g)`: the SRID its GEOMETRY(srid) or GEOGRAPHY type fixes, or a GEOMETRY(ANY)'s own where TO_GEOMETRY read it, NULL for NULL; any other GEOMETRY(ANY) keeps an SRID on each value, which DuckDB's GEOMETRY does not.
fn srid(values: &[Emitted]) -> Option<Emitted> {
    let [shape] = values else { return None };
    let srid = match (shape.data_type, &shape.srid) {
        (DatabricksType::Geometry(Some(srid)), _) => srid.to_string(),
        (DatabricksType::Geography(Some(srid)), _) => srid.to_string(),
        (DatabricksType::Geometry(None), Some(srid)) => srid.clone(),
        _ => return None,
    };
    Some(typed(
        format!(
            "(CASE WHEN {} IS NULL THEN NULL ELSE CAST({srid} AS INTEGER) END)",
            shape.sql
        ),
        DatabricksType::Int,
    ))
}

/// The shape `source` reads as: NULL for NULL, `refusal` when `rejected_when` holds, else `accepted`, with `source` bound to SOURCE_BOUND.
fn read(
    source: &str,
    (rejected_when, refusal): (&str, &str),
    accepted: &str,
    shape_type: DatabricksType,
) -> Emitted {
    let s = SOURCE_BOUND;
    typed(
        format!(
            "list_transform([{source}], lambda {s}: CASE WHEN {s} IS NULL THEN CAST(NULL AS GEOMETRY) \
             WHEN {rejected_when} THEN {refusal} ELSE {accepted} END)[1]"
        ),
        shape_type,
    )
}

/// `body` of the shape `shape`, bound to GEOMETRY_BOUND, when `guard` holds; NULL for NULL, a raise otherwise.
fn written(shape: &Emitted, body: &str, guard: &str, data_type: DatabricksType) -> Emitted {
    let g = GEOMETRY_BOUND;
    let duckdb = data_type.duckdb_name();
    typed(
        format!(
            "list_transform([{}], lambda {g}: CASE WHEN {g} IS NULL THEN CAST(NULL AS {duckdb}) \
             WHEN {guard} THEN {body} ELSE CAST(error('{UNRECORDED_SHAPE_ERROR}') AS {duckdb}) END)[1]",
            shape.sql
        ),
        data_type,
    )
}

/// Whether text `s` is no shape to any reading: empty, or beginning with no WKT word and no space.
fn wkt_rejected(s: &str) -> String {
    format!(
        "({s} = '' OR (NOT regexp_matches({s}, '^\\s') AND NOT regexp_matches(upper({s}), '^({WKT_WORDS})')))"
    )
}

/// Whether text `s` opens more or fewer parentheses than it closes, which no WKT reading takes.
fn unbalanced(s: &str) -> String {
    format!(
        "(length({s}) - length(replace({s}, '(', '')) <> length({s}) - length(replace({s}, ')', '')))"
    )
}

/// Whether text `s` is no GeoJSON to any reading: empty, or beginning with neither `{{` nor a space.
fn geojson_rejected(s: &str) -> String {
    format!("({s} = '' OR NOT regexp_matches({s}, '^[\\s{{]'))")
}

/// Whether the GeoJSON text `s` is a Point the recordings show ST_GEOMFROMGEOJSON rejecting: of type `point` in lower case, or with a coordinate that is an array, a string or a number past the DOUBLE range.
fn geojson_point_rejected(s: &str) -> String {
    let json = format!("(CASE WHEN json_valid({s}) THEN {s} ELSE '{{}}' END)");
    let c = COORDINATE_BOUND;
    format!(
        "(json_extract_string({json}, '$.type') = 'point' OR (json_extract_string({json}, '$.type') = 'Point' \
         AND list_bool_or(list_transform(json_extract({json}, '$.coordinates[*]'), lambda {c}: \
         json_type({c}) IN ('ARRAY', 'VARCHAR') OR coalesce(isinf(TRY_CAST(CAST({c} AS VARCHAR) AS DOUBLE)), FALSE)))))"
    )
}

/// Whether bytes `b` are no WKB to any reading: fewer than a byte order and a shape type, or a byte order other than 0 or 1.
fn wkb_rejected(b: &str) -> String {
    format!("(octet_length({b}) < 5 OR left(hex({b}), 2) NOT IN ('00', '01'))")
}

/// Whether the WKT text `s` reads as `shape`, both written alike as `reading` takes text.
fn wkt_read(s: &str, shape: &str, reading: Reading) -> String {
    let normalized = |text: &str| match reading {
        Reading::Geography => format!("regexp_replace({text}, ' *([(),]) *', '\\1', 'g')"),
        Reading::Geometry | Reading::GeometryText => format!(
            "upper(regexp_replace(regexp_replace({text}, ' +', ' ', 'g'), ' *([(),]) *', '\\1', 'g'))"
        ),
    };
    let text = normalized(s);
    let (recorded, alike) = match reading {
        Reading::GeometryText => {
            let own = normalized(&format!("ST_AsText({shape})"));
            let laid_out = normalized(&layout(&format!("ST_AsText({shape})")));
            (
                recorded_text(shape),
                format!(
                    "{} IN ({}, {}) AND {} = {}",
                    skeleton(&text),
                    skeleton(&laid_out),
                    skeleton(&own),
                    coordinates(&text),
                    coordinates(&own)
                ),
            )
        }
        Reading::Geography | Reading::Geometry => (
            recorded(shape),
            format!("{text} = {}", spaced(&format!("ST_AsText({shape})"))),
        ),
    };
    format!("coalesce({shape} IS NOT NULL AND {recorded} AND {alike}, FALSE)")
}

/// The text `text` with each number replaced by `#`, to compare shapes apart from their numbers.
fn skeleton(text: &str) -> String {
    format!("regexp_replace({text}, '{READ_NUMBER}', '#', 'g')")
}

/// The numbers of the text `text`, as DOUBLEs.
fn coordinates(text: &str) -> String {
    let n = NUMBER_BOUND;
    format!(
        "list_transform(regexp_extract_all({text}, '{READ_NUMBER}'), lambda {n}: TRY_CAST({n} AS DOUBLE))"
    )
}

/// Whether the WKB bytes `b` read as `shape`, a recorded shape whose own little-endian WKB they are, or, for a GEOMETRY 2D point where `widened`, whose own big-endian WKB they are; any other big-endian bytes, such as EWKB whose SRID DuckDB drops, read as no recorded shape.
fn wkb_read(b: &str, shape: &str, widened: bool) -> String {
    let wkb = format!("hex(ST_AsWKB({shape}))");
    let big_endian_point = match widened {
        true => format!(
            " OR (left({wkb}, 10) = '0101000000' AND hex({b}) = ('0000000001' || {} || {}))",
            big_endian(&format!("substr({wkb}, 11, 16)")),
            big_endian(&format!("substr({wkb}, 27, 16)"))
        ),
        false => String::new(),
    };
    format!(
        "coalesce({shape} IS NOT NULL AND {} AND (ST_AsWKB({shape}) = {b}{big_endian_point}), FALSE)",
        recorded(shape)
    )
}

/// The hex digits `hex` of one little-endian field, written big-endian: its bytes in reverse order.
fn big_endian(hex: &str) -> String {
    format!("array_to_string(list_reverse(regexp_extract_all({hex}, '..')), '')")
}

/// Whether the GeoJSON text `s` reads as `shape`, a shape whose GeoJSON reading the recordings show: `s` has its type and its coordinates, nested alike and equal in value, in members in any order, beside no member whose reading no recording shows, as the recordings show Databricks reading `{"coordinates":[1.5,-2.25],"type":"Point","extra":1}`. Where `widened`, as for ST_GEOMFROMGEOJSON, it also reads a MULTIPOINT and a POINT with a Z coordinate, and reads past a `bbox` of a two-dimensional Point that is its coordinates twice, the EPSG:4326 `crs` and empty `properties`, as the recordings show it doing. DuckDB evaluates every operand of AND, so text that is no JSON reaches the JSON functions as `{}`.
fn geojson_read(s: &str, shape: &str, widened: bool) -> String {
    let own = format!("ST_AsGeoJSON({shape})");
    let json = format!("(CASE WHEN json_valid({s}) THEN {s} ELSE '{{}}' END)");
    let member =
        |json: &str, name: &str| format!("CAST(json_extract({json}, '$.{name}') AS VARCHAR)");
    let bbox = member(&json, "bbox");
    let own_coordinates = coordinates(&member(&own, "coordinates"));
    let (recorded, unread) = match widened {
        true => (geojson_recorded(shape), GEOMETRY_UNREAD_MEMBERS),
        false => (recorded(shape), UNREAD_MEMBERS),
    };
    format!(
        "coalesce({shape} IS NOT NULL AND {recorded} AND NOT list_has_any(json_keys({json}), {unread}) \
         AND ({bbox} IS NULL OR (json_extract_string({own}, '$.type') = 'Point' AND {} = '[#,#,#,#]' \
         AND {} = list_concat({own_coordinates}, {own_coordinates}))) \
         AND coalesce({} = '{GEOJSON_CRS}', TRUE) AND coalesce({} = '{{}}', TRUE) \
         AND json_extract_string({json}, '$.type') = json_extract_string({own}, '$.type') \
         AND {} = {} AND {} = {}, FALSE)",
        skeleton(&bbox),
        coordinates(&bbox),
        member(&json, "crs"),
        member(&json, "properties"),
        skeleton(&member(&json, "coordinates")),
        skeleton(&member(&own, "coordinates")),
        coordinates(&member(&json, "coordinates")),
        coordinates(&member(&own, "coordinates"))
    )
}

/// Whether `shape` is one whose GeoJSON reading the recordings show: a recorded shape, a MULTIPOINT of two-dimensional points or a POINT with a Z coordinate, its coordinates finite and compared by value, as they show Databricks reading `[1e-7,1.5e7]`.
fn geojson_recorded(shape: &str) -> String {
    let point = "[^ (),]+ [^ (),]+";
    recorded_kinds(
        shape,
        &format!("POINT Z \\({point} [^ (),]+\\)|MULTIPOINT \\({point}(, {point})*\\)"),
        GEOJSON_UNRECORDED_COORDINATE,
    )
}

/// Whether `shape` is one whose reading and writing the recordings show: a two-dimensional POINT, a LINESTRING of two or more points, or a POLYGON of one closed ring of four or more points, its coordinates written as plain decimals of at most COORDINATE_DIGITS significant digits.
fn recorded(shape: &str) -> String {
    recorded_kinds(shape, "", UNRECORDED_COORDINATE)
}

/// Whether `shape` is a two-dimensional POINT, a LINESTRING of two or more points, a POLYGON of one closed ring of four or more points, or WKT fully matching `also` when it is not empty, with no coordinate matching `unrecorded` or of more than COORDINATE_DIGITS significant digits.
fn recorded_kinds(shape: &str, also: &str, unrecorded: &str) -> String {
    let text = format!("ST_AsText({shape})");
    let point = "[^ (),]+ [^ (),]+";
    let c = COORDINATE_BOUND;
    let also = match also {
        "" => String::new(),
        also => format!("OR regexp_full_match({text}, '{also}') "),
    };
    format!(
        "((regexp_full_match({text}, 'POINT \\({point}\\)') \
         OR regexp_full_match({text}, 'LINESTRING \\({point}(, {point})+\\)') {also}\
         OR (regexp_full_match({text}, 'POLYGON \\(\\(({point}, ){{3,}}{point}\\)\\)') \
         AND regexp_extract({text}, '\\(\\(([^,]+),', 1) = regexp_extract({text}, ', ([^,]+)\\)\\)$', 1))) \
         AND NOT list_bool_or(list_transform(regexp_extract_all({text}, '[^ (),A-Z]+'), lambda {c}: \
         regexp_matches({c}, '{unrecorded}') \
         OR length(ltrim(regexp_replace(regexp_replace({c}, 'e.*', ''), '[^0-9]', '', 'g'), '0')) > {COORDINATE_DIGITS})))"
    )
}

/// Whether `shape` is one whose WKT and GeoJSON the recordings show Databricks reading and writing: a recorded shape's kind, a POLYGON with holes, its every ring closed and of four or more points, a MULTIPOINT of at least one point, beside any empty ones, a GEOMETRYCOLLECTION of POINTs and LINESTRINGs, an empty POINT, MULTIPOINT or GEOMETRYCOLLECTION, or a POINT or LINESTRING with Z coordinates, its coordinates finite.
fn recorded_text(shape: &str) -> String {
    let text = format!("ST_AsText({shape})");
    let point = "[^ (),]+ [^ (),]+";
    let ring = format!("\\(({point}, ){{3,}}{point}\\)");
    let member = format!("(POINT \\({point}\\)|LINESTRING \\({point}(, {point})+\\))");
    let r = RING_BOUND;
    format!(
        "((regexp_full_match({text}, 'POINT (\\({point}\\)|Z \\({point} [^ (),]+\\)|EMPTY)') \
         OR regexp_full_match({text}, 'LINESTRING (\\({point}(, {point})+\\)|Z \\({point} [^ (),]+(, {point} [^ (),]+)+\\))') \
         OR regexp_full_match({text}, '(MULTIPOINT|GEOMETRYCOLLECTION) EMPTY') \
         OR regexp_full_match({text}, 'MULTIPOINT \\((EMPTY, )*{point}(, ({point}|EMPTY))*\\)') \
         OR regexp_full_match({text}, 'GEOMETRYCOLLECTION \\({member}(, {member})*\\)') \
         OR (regexp_full_match({text}, 'POLYGON \\({ring}(, {ring})*\\)') \
         AND list_bool_and(list_transform(regexp_extract_all({text}, '\\(([^()]+)\\)', 1), lambda {r}: \
         string_split({r}, ', ')[1] = string_split({r}, ', ')[-1])))) \
         AND NOT regexp_matches({text}, 'nan|inf'))"
    )
}

/// Whether every coordinate of `shape` is a whole number.
fn whole_coordinates(shape: &str) -> String {
    let c = COORDINATE_BOUND;
    format!(
        "list_bool_and(list_transform(regexp_extract_all(ST_AsText({shape}), '[^ (),A-Z]+'), lambda {c}: \
         regexp_full_match({c}, '-?[0-9]+')))"
    )
}

/// `shape` as a `shape_type` holds it: a GEOGRAPHY raises when a coordinate lies past longitude 180 or latitude 90.
fn in_range(shape: &str, shape_type: &DatabricksType) -> String {
    out_of_range(shape, shape_type, &raise(GEOGRAPHY_RANGE_ERROR))
}

/// `shape` as a `shape_type` holds it, read from WKT: Databricks rejects a GEOGRAPHY coordinate past longitude 180 or latitude 90 in WKT as an invalid argument.
fn wkt_in_range(shape: &str, shape_type: &DatabricksType) -> String {
    out_of_range(shape, shape_type, &rejected(WKT_REJECTED))
}

/// `shape` as a `shape_type` holds it, `raised` where a GEOGRAPHY coordinate lies past longitude 180 or latitude 90.
fn out_of_range(shape: &str, shape_type: &DatabricksType, raised: &str) -> String {
    match shape_type {
        DatabricksType::Geography(_) => format!(
            "(CASE WHEN {} THEN {raised} ELSE {shape} END)",
            outside_geography(shape),
        ),
        _ => shape.to_owned(),
    }
}

/// Whether a coordinate of `shape` lies past longitude 180 or latitude 90.
fn outside_geography(shape: &str) -> String {
    let (c, p) = (COORDINATE_BOUND, POSITION_BOUND);
    format!(
        "list_bool_or(list_transform(regexp_extract_all(ST_AsText({shape}), '[^ (),A-Z]+'), lambda {c}, {p}: \
         abs(CAST({c} AS DOUBLE)) > CASE WHEN {p} % 2 = 1 THEN 180 ELSE 90 END))"
    )
}

/// A raise of `message`, typed GEOMETRY.
fn raise(message: &str) -> String {
    format!("CAST(error('{message}') AS GEOMETRY)")
}

/// A raise for an argument no reading takes, typed GEOMETRY.
fn rejected(message: &str) -> String {
    raise(&format!("{ARGUMENT_REJECTED}: {message}"))
}
