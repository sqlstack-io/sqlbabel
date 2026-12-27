//! Shapes decoded from literal WKT, WKB or GeoJSON text, looked up per literal; other columns stay refused.

use serde_json::Value;
use sqlbabel_blocks::spatial::main::{
    decode_shape::decode_shape, members::members, valid_member::valid_member,
};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{bound_column, string_literal};
use crate::duckdb::conversion::_helpers::databricks::json_kinds::guard_tag;
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::spatial::normalized;
use crate::duckdb::conversion::_helpers::support::recognition::parsed_expression as formula;
use crate::duckdb::conversion::_helpers::support::tree::outside;
use crate::duckdb::conversion::constants::MAX_DECIMAL_PRECISION;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

const GEOGRAPHIC_SRID: i64 = 4326;

type Points = Vec<(i64, i64)>;
const MAX_DIGITS: u32 = 12;
const PARSE_FAILURE: &str = ": Error parsing geometry input";
const UPPER: &str = "upper";
const HEX: &str = "hex";
pub(super) const AUTO: &str = "list_transform";
const AUTO_INPUT: &str =
    r"list_transform([{}], lambda raw: IF(regexp_matches(raw, '^\s*[\{\[]'), raw, upper(raw)))[1]";
const POINT_WKB_DIGITS: usize = 42;
const POINT_EWKB_DIGITS: usize = 50;
const POINT_WKB: &str = "0101000000";
const POINT_EWKB: &str = "0101000020";
const RING_WKB: &str = "01030000000100000005000000";
const REFERENCE_DIGITS: usize = 8;
const COORDINATE_DIGITS: usize = 16;
const HEX_LITERAL: &str = "unhex(list_transform([''], lambda src: CASE WHEN src IS NOT NULL THEN coalesce(CASE WHEN regexp_full_match(src, '(?:[0-9A-Fa-f]{2})*') THEN upper(src) END, CAST(CAST(CAST('sqlbabel:100115#?: The following string is not a legal hex-encoded value' AS INTEGER) AS \"NULL\") AS VARCHAR)) END)[1])";
const HEX_SLOT: &str =
    "/function/args/0/subscript/this/function/args/0/array/expressions/0/literal/value";
pub(super) const POINT: &str = "POINT";
pub(super) const POLYGON: &str = "POLYGON";
const LINE_POINTS: usize = 2;
const RING_POINTS: usize = 5;
const RING_CORNERS: usize = 4;
const RECTANGLE_SIDES: usize = 2;
const HALF_TURN: u64 = 180;
const MAX_LONGITUDE: u64 = 81;
const MAX_LATITUDE: u64 = 80;

struct Lookup {
    column: String,
    outcomes: Vec<(String, Outcome)>,
    failure: Option<String>,
}

pub(super) fn literal_only() -> Refusal {
    outside(
        "geometry",
        "spatial constructors translate only literal WKT or WKB inputs".to_owned(),
    )
}

#[derive(Clone, Copy)]
pub(super) struct Decoder {
    wkb: bool,
    pub(super) geographic: bool,
    allow_invalid: bool,
    srid: Option<i64>,
    pub(super) auto: bool,
    pub(super) tolerant: bool,
}

enum Outcome {
    Shape {
        wkt: String,
        srid: i64,
        kind: String,
        points: Vec<(i64, i64)>,
    },
    Malformed,
}

/// The column a constructor reads through `upper`, `hex` or format detection.
pub(super) fn source_column(node: &Value) -> Option<(&Value, &'static str)> {
    let call = &node["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0];
    let detected = &call["subscript"]["this"]["function"];
    if detected["name"] == AUTO {
        let column = detected["args"][0]["array"]["expressions"][0].get("column")?;
        return Some((column, AUTO));
    }
    let name = [UPPER, HEX]
        .into_iter()
        .find(|name| call["function"]["name"] == *name)?;
    Some((call["function"]["args"][0].get("column")?, name))
}

/// Each row holds checked hex text, so the binary value reads back as that hex in upper case.
fn hex_values(node: &Value, index: usize) -> Result<Option<Vec<String>>, Refusal> {
    let mut values: Vec<String> = Vec::new();
    let mut rows = vec![node];
    while let Some(row) = rows.pop() {
        if let Some(union) = row.get("union") {
            rows.extend([&union["right"], &union["left"]]);
            continue;
        }
        let mut cell = normalized(&row["select"]["expressions"][index]["alias"]["this"]);
        let Some(slot) = cell.pointer_mut(HEX_SLOT) else {
            return Ok(None);
        };
        let text = slot.as_str().unwrap_or_default().to_owned();
        *slot = Value::String(String::new());
        let legal = text.len() % 2 == 0 && text.bytes().all(|b| b.is_ascii_hexdigit());
        if !legal || !matches_formula(&cell, HEX_LITERAL)? {
            return Ok(None);
        }
        values.push(text.to_ascii_uppercase());
    }
    Ok(Some(values))
}

/// Records the hex each binary literal column holds, for constructors reading it through `hex`.
pub(super) fn hex_columns(
    node: &Value,
    columns: &[(String, DuckdbType)],
) -> Result<Vec<(String, Vec<String>)>, Refusal> {
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    for (index, (name, ty)) in columns.iter().enumerate() {
        if *ty == DuckdbType::Blob
            && let Some(values) = hex_values(node, index)?
        {
            found.push((name.clone(), values));
        }
    }
    Ok(found)
}

fn integers(node: &Value) -> Vec<i64> {
    match node {
        Value::Array(items) => items.iter().flat_map(integers).collect(),
        Value::Object(fields) => {
            let own: Option<i64> = fields
                .get("value")
                .and_then(Value::as_str)
                .and_then(number)
                .filter(|n| n.is_positive());
            own.into_iter()
                .chain(fields.values().flat_map(integers))
                .collect()
        }
        _ => Vec::new(),
    }
}

fn parse_failure(node: &Value) -> Option<String> {
    tagged(node, PARSE_FAILURE)
}

/// The reader's tagged message ending in `suffix`.
pub(super) fn tagged(node: &Value, suffix: &str) -> Option<String> {
    match node {
        Value::Array(items) => items.iter().find_map(|x| tagged(x, suffix)),
        Value::Object(fields) => fields.values().find_map(|x| tagged(x, suffix)),
        Value::String(s) if s.starts_with("sqlbabel:") && s.ends_with(suffix) => Some(s.clone()),
        _ => None,
    }
}

/// The constructors a source column can feed, each with its format and reference system.
fn constructors(call: &str) -> &'static [&'static str] {
    const DETECTING: [&str; 4] = [
        "TO_GEOGRAPHY",
        "TO_GEOMETRY",
        "TRY_TO_GEOGRAPHY",
        "TRY_TO_GEOMETRY",
    ];
    match call {
        AUTO => &DETECTING,
        HEX => &[
            "ST_GEOGFROMWKB",
            "ST_GEOMFROMWKB",
            "TO_GEOGRAPHY",
            "TO_GEOMETRY",
            "TRY_TO_GEOGRAPHY",
            "TRY_TO_GEOMETRY",
        ],
        _ => &[
            "ST_GEOGFROMWKT",
            "ST_GEOMFROMWKT",
            "ST_GEOGFROMWKB",
            "ST_GEOMFROMWKB",
        ],
    }
}

pub(super) fn decoder(shape: &Value, input: &str, call: &str) -> Result<Option<Decoder>, Refusal> {
    let mut ids: Vec<i64> = integers(shape);
    ids.sort_unstable();
    ids.dedup();
    let source = if call == AUTO {
        AUTO_INPUT.replace("{}", input)
    } else {
        format!("{call}({input})")
    };
    for &name in constructors(call) {
        let geographic = name.contains("GEOG");
        let auto = name.starts_with("TO_") || name.starts_with("TRY_");
        let wkb = name.ends_with("WKB");
        for allow_invalid in [false, true] {
            let mut references: Vec<(String, String, Option<i64>)> = if geographic {
                vec![(GEOGRAPHIC_SRID.to_string(), String::new(), None)]
            } else {
                vec![("coalesce(g[2],0)".to_owned(), String::new(), None)]
            };
            if !geographic {
                references.extend(ids.iter().map(|id| {
                    (
                        id.to_string(),
                        format!("coalesce(g[2],{id}) = {id} AND "),
                        Some(*id),
                    )
                }));
            }
            for (srid, compatible, id) in references {
                let expected = decode_shape(
                    (&source, &srid, &compatible),
                    name,
                    geographic,
                    allow_invalid,
                );
                if matches_formula(shape, &expected)? {
                    return Ok(Some(Decoder {
                        wkb,
                        geographic,
                        allow_invalid,
                        srid: id,
                        auto,
                        tolerant: name.starts_with("TRY_"),
                    }));
                }
            }
        }
    }
    Ok(None)
}

fn number(text: &str) -> Option<i64> {
    let Ok(n) = text.parse::<i64>() else {
        return None;
    };
    (n.to_string() == text && n.unsigned_abs() < 10_u64.pow(MAX_DIGITS)).then_some(n)
}

/// Canonical integer WKT reads back unchanged; anything else is not provable here.
fn canonical(body: &str) -> Option<(&str, Vec<(i64, i64)>)> {
    let (kind, rest) = body.split_once('(')?;
    let inner = rest.strip_suffix(')')?;
    let inner = match kind {
        "POLYGON" => inner.strip_prefix('(')?.strip_suffix(')')?,
        "POINT" | "LINESTRING" => inner,
        _ => return None,
    };
    let mut points: Vec<(i64, i64)> = Vec::new();
    for pair in inner.split(',') {
        let (x, y) = pair.split_once(' ')?;
        points.push((number(x)?, number(y)?));
    }
    let fits = match kind {
        "POINT" => points.len() == 1,
        "LINESTRING" => points.len() >= LINE_POINTS,
        _ => points.len() == RING_POINTS,
    };
    fits.then_some((kind, points))
}

/// Bare words, or a point or line with one bare coordinate, cannot be read by any WKT parser.
fn unparsable(body: &str) -> bool {
    let words = !body.is_empty()
        && body.bytes().all(|b| b.is_ascii_alphabetic() || b == b' ')
        && !body.contains("EMPTY");
    words
        || ["POINT(", "LINESTRING("].iter().any(|kind| {
            body.strip_prefix(kind)
                .and_then(|rest| rest.strip_suffix(')'))
                .is_some_and(|n| number(n).is_some())
        })
}

fn sign(n: i128) -> i128 {
    n.signum()
}

/// Mirrors the reader's member validity; a degenerate turn is outside its domain.
pub(super) fn validity(kind: &str, p: &[(i64, i64)]) -> Result<bool, Refusal> {
    match kind {
        "POINT" => Ok(true),
        "LINESTRING" => {
            let mut distinct = p.to_vec();
            distinct.sort_unstable();
            distinct.dedup();
            if distinct.len() > 1 {
                Ok(true)
            } else {
                Err(literal_only())
            }
        }
        _ => {
            if p.first() != p.last() {
                return Err(literal_only());
            }
            let n = p.len();
            let wide = |v: (i64, i64)| (i128::from(v.0), i128::from(v.1));
            let turns: Vec<i128> = (0..n - 1)
                .map(|i| {
                    let (a, b, c) = (wide(p[i]), wide(p[i + 1]), wide(p[(i + 1) % (n - 1) + 1]));
                    sign((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0))
                })
                .collect();
            if turns.contains(&0) {
                return Err(literal_only());
            }
            Ok(turns.iter().sum::<i128>() != 0)
        }
    }
}

fn in_domain(d: Decoder, text: &str, kind: &str, p: &[(i64, i64)]) -> bool {
    if kind == POLYGON && !d.allow_invalid && !d.auto {
        return false;
    }
    let mut distinct = p.to_vec();
    distinct.sort_unstable();
    distinct.dedup();
    if !d.geographic {
        if d.auto && !d.allow_invalid {
            return validity(kind, p).unwrap_or(false);
        }
        return d.allow_invalid || kind == POINT || distinct.len() > 1;
    }
    let digit_then = |next: &[u8]| {
        text.as_bytes()
            .windows(2)
            .any(|w| w[0].is_ascii_digit() && next.contains(&w[1]))
    };
    if text.contains('.') || digit_then(b"+-E") {
        return false;
    }
    let short = p.len() == LINE_POINTS;
    let bounds = p.iter().all(|(x, y)| {
        x.unsigned_abs() < if short { HALF_TURN } else { MAX_LONGITUDE }
            && y.unsigned_abs() <= MAX_LATITUDE
    });
    let arc = !short || p[0].0.abs_diff(p[1].0) != HALF_TURN;
    let shape = if kind == POLYGON {
        let xs = p
            .iter()
            .map(|v| v.0)
            .collect::<std::collections::BTreeSet<_>>();
        let ys = p
            .iter()
            .map(|v| v.1)
            .collect::<std::collections::BTreeSet<_>>();
        p.first() == p.last()
            && distinct.len() == RING_CORNERS
            && xs.len() == RECTANGLE_SIDES
            && ys.len() == RECTANGLE_SIDES
            && (d.allow_invalid || p.windows(2).all(|e| e[0].0 == e[1].0 || e[0].1 == e[1].1))
    } else {
        distinct.len() == p.len()
    };
    bounds && arc && shape
}

/// A decoded literal's reference, kind and vertices, or nothing when it is malformed.
pub(super) fn decoded(d: Decoder, value: &str) -> Result<Option<(i64, String, Points)>, Refusal> {
    Ok(match decode(d, value)? {
        Outcome::Shape {
            srid, kind, points, ..
        } => Some((srid, kind, points)),
        Outcome::Malformed => None,
    })
}

fn decode(d: Decoder, value: &str) -> Result<Outcome, Refusal> {
    if d.auto {
        return detected(d, value);
    }
    if d.wkb {
        return decode_wkb(d, value);
    }
    decode_wkt(d, value)
}

/// Mirrors format detection: WKB points, GeoJSON points, then WKT; other hex or JSON is refused.
fn detected(d: Decoder, value: &str) -> Result<Outcome, Refusal> {
    if value.trim_start().starts_with(['{', '[']) {
        let (x, y) = geojson_point(value).ok_or_else(literal_only)?;
        let wkt = format!("POINT({x} {y})");
        return resolved(
            d,
            Parsed {
                given: None,
                wkt: &wkt,
                text: value,
                kind: POINT,
                points: vec![(x, y)],
            },
        );
    }
    let s = value.to_ascii_uppercase();
    let hex = !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit());
    let point = (s.starts_with(POINT_WKB) && s.len() == POINT_WKB_DIGITS)
        || (s.starts_with(POINT_EWKB) && s.len() == POINT_EWKB_DIGITS);
    match (hex, point) {
        (true, true) => decode_wkb(Decoder { wkb: true, ..d }, value),
        (true, false) => Err(literal_only()),
        _ => decode_wkt(d, value),
    }
}

/// A GeoJSON point with integer coordinates, spaced only by blanks between its tokens.
fn geojson_point(value: &str) -> Option<(i64, i64)> {
    const OPENING: [&str; 8] = [
        "{",
        "\"type\"",
        ":",
        "\"Point\"",
        ",",
        "\"coordinates\"",
        ":",
        "[",
    ];
    if value.chars().any(|c| c.is_whitespace() && c != ' ') {
        return None;
    }
    let mut rest = value;
    for token in OPENING {
        rest = rest.trim_start_matches(' ').strip_prefix(token)?;
    }
    let (x, rest) = rest.split_once(',')?;
    let (y, rest) = rest.split_once(']')?;
    let rest = rest.trim_start_matches(' ').strip_prefix('}')?;
    if !rest.trim_matches(' ').is_empty() {
        return None;
    }
    Some((number(x.trim_matches(' '))?, number(y.trim_matches(' '))?))
}

fn decode_wkt(d: Decoder, value: &str) -> Result<Outcome, Refusal> {
    if !value.is_ascii() || value.contains(['+', '\t', '\n', '\r']) {
        return Err(literal_only());
    }
    let s = value.to_ascii_uppercase();
    let (text_srid, body) = match s.split_once(';') {
        None => (None, s.as_str()),
        Some((prefix, body)) if !body.contains(';') => {
            let digits = prefix.strip_prefix("SRID=").ok_or_else(literal_only)?;
            (Some(number(digits).ok_or_else(literal_only)?), body)
        }
        Some(_) => return Err(literal_only()),
    };
    if body != body.trim() || body.contains("  ") {
        return Err(literal_only());
    }
    if !d.geographic
        && s.as_bytes()
            .windows(2)
            .any(|w| w[0].is_ascii_digit() && w[1] == b'-')
    {
        return Ok(Outcome::Malformed);
    }
    let Some((kind, points)) = canonical(body) else {
        return if unparsable(body) {
            Ok(Outcome::Malformed)
        } else {
            Err(literal_only())
        };
    };
    if body.contains("-0 ") || body.contains("-0,") || body.contains("-0)") {
        return Err(literal_only());
    }
    resolved(
        d,
        Parsed {
            given: text_srid,
            wkt: body,
            text: &s,
            kind,
            points,
        },
    )
}

/// A parsed literal before the reader's reference and domain checks.
struct Parsed<'a> {
    given: Option<i64>,
    wkt: &'a str,
    text: &'a str,
    kind: &'a str,
    points: Vec<(i64, i64)>,
}

/// The reader rejects a foreign geographic reference, then requires the shape's domain.
fn resolved(d: Decoder, parsed: Parsed) -> Result<Outcome, Refusal> {
    let Parsed {
        given,
        wkt,
        text,
        kind,
        points,
    } = parsed;
    if d.geographic && given.is_some_and(|id| id != GEOGRAPHIC_SRID) {
        return Ok(Outcome::Malformed);
    }
    let srid = match (d.geographic, d.srid) {
        (true, _) => GEOGRAPHIC_SRID,
        (false, None) => given.unwrap_or(0),
        (false, Some(id)) if given.unwrap_or(id) == id => id,
        (false, Some(_)) => return Err(literal_only()),
    };
    if !in_domain(d, text, kind, &points) {
        return Err(literal_only());
    }
    Ok(Outcome::Shape {
        wkt: wkt.to_owned(),
        srid,
        kind: kind.to_owned(),
        points,
    })
}

/// Little-endian integer coordinates print exactly; any other double is not provable here.
fn coordinates(hex: &str) -> Result<Vec<(i64, i64)>, Refusal> {
    let mut values: Vec<i64> = Vec::new();
    for start in (0..hex.len()).step_by(COORDINATE_DIGITS) {
        let bits = u64::from_str_radix(&hex[start..start + COORDINATE_DIGITS], 16)
            .map_err(|_| literal_only())?
            .swap_bytes();
        values.push(number(&f64::from_bits(bits).to_string()).ok_or_else(literal_only)?);
    }
    Ok(values.chunks(2).map(|xy| (xy[0], xy[1])).collect())
}

/// Mirrors the reader: points, or five-point rings when invalid shapes are allowed.
fn decode_wkb(d: Decoder, value: &str) -> Result<Outcome, Refusal> {
    let s = value.to_ascii_uppercase();
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(literal_only());
    }
    if d.allow_invalid
        && let Some(ring) = s.strip_prefix(RING_WKB)
        && ring.len() == RING_POINTS * 2 * COORDINATE_DIGITS
    {
        let points = coordinates(ring)?;
        let pairs: Vec<String> = points.iter().map(|(x, y)| format!("{x} {y}")).collect();
        let wkt = format!("POLYGON(({}))", pairs.join(","));
        return resolved(
            d,
            Parsed {
                given: None,
                wkt: &wkt,
                text: &wkt,
                kind: POLYGON,
                points,
            },
        );
    }
    let (given, payload) = if let Some(rest) = s.strip_prefix(POINT_WKB) {
        (None, rest)
    } else if let Some(rest) = s.strip_prefix(POINT_EWKB)
        && rest.len() >= REFERENCE_DIGITS
    {
        let (reference, rest) = rest.split_at(REFERENCE_DIGITS);
        let id = u32::from_str_radix(reference, 16)
            .map_err(|_| literal_only())?
            .swap_bytes();
        let id = i32::try_from(id).map_err(|_| literal_only())?;
        (Some(i64::from(id)), rest)
    } else {
        return Err(literal_only());
    };
    if payload.len() % 2 != 0 || payload.len() > 2 * COORDINATE_DIGITS {
        return Err(literal_only());
    }
    if payload.len() < 2 * COORDINATE_DIGITS {
        return Ok(Outcome::Malformed);
    }
    let points = coordinates(payload)?;
    let (x, y) = points[0];
    let wkt = format!("POINT({x} {y})");
    resolved(
        d,
        Parsed {
            given,
            wkt: &wkt,
            text: &wkt,
            kind: POINT,
            points,
        },
    )
}

fn lookup(
    site: &Lookup,
    ty: &str,
    value: impl Fn(&Outcome) -> Result<String, Refusal>,
) -> Result<String, Refusal> {
    if site.outcomes.is_empty() {
        return Ok(format!("CAST(NULL AS {ty})"));
    }
    let mut sql = format!("CASE {}", site.column);
    for (literal, outcome) in &site.outcomes {
        let result = match (outcome, &site.failure) {
            (Outcome::Malformed, Some(failure)) => {
                format!("CAST(RAISE_ERROR({}) AS {ty})", string_literal(failure))
            }
            _ => value(outcome)?,
        };
        sql.push_str(&format!(" WHEN {} THEN {result}", string_literal(literal)));
    }
    sql.push_str(" END");
    Ok(sql)
}

/// Reads back only the text, reference, null test and validity of each literal shape.
pub(super) fn text_shape(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    if super::spatial_relations::sites(node, "").is_empty() {
        return literal_read(node, input);
    }
    let read = match super::spatial_relations::relation(node, input, log) {
        Ok(None) => literal_read(node, input),
        found => found,
    };
    match read {
        Err(_unproved) => Ok(None),
        read => read,
    }
}

/// A detected format leaves unproved reads to the other spatial rules.
fn literal_read(
    node: &Value,
    input: &DatabricksInput,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let mut tree: Value = normalized(node);
    let mut stack = vec![&mut tree];
    let (shape, col, call) = loop {
        let Some(candidate) = stack.pop() else {
            return Ok(None);
        };
        if let Some((col, call)) = source_column(candidate) {
            let col = col.clone();
            break (candidate, col, call);
        }
        match candidate {
            Value::Array(items) => stack.extend(items),
            Value::Object(fields) => stack.extend(fields.values_mut()),
            _ => {}
        }
    };
    let Some(d) = decoder(shape, &qualified(&col)?, call)? else {
        return Ok(None);
    };
    if !d.tolerant && guard_tag(node).is_none() {
        return Ok(None);
    }
    let (ty, known, column) = if call == HEX {
        (DuckdbType::Blob, &input.hex_values, "HEX(`{}`)")
    } else {
        (DuckdbType::Varchar, &input.text_values, "`{}`")
    };
    let Ok((key, bound)) = bound_column(&col, input) else {
        return Err(literal_only());
    };
    let Some((_, values)) = known
        .iter()
        .find(|(k, _)| k == &key)
        .filter(|_| bound == ty)
    else {
        return Err(literal_only());
    };
    let site = Lookup {
        column: column.replace("{}", &key),
        outcomes: values
            .iter()
            .map(|v| Ok((v.clone(), decode(d, v)?)))
            .collect::<Result<Vec<_>, Refusal>>()?,
        failure: if d.tolerant {
            None
        } else {
            Some(parse_failure(node).ok_or_else(literal_only)?)
        },
    };
    *shape = formula("NULL")?;
    let wkt = |o: &Outcome| match o {
        Outcome::Shape { wkt, .. } => Ok(string_literal(wkt)),
        _ => Ok("CAST(NULL AS STRING)".to_owned()),
    };
    if matches_formula(&tree, "(NULL)['wkt']")? {
        return Ok(Some((lookup(&site, "STRING", wkt)?, DuckdbType::Varchar)));
    }
    if matches_formula(&tree, "CAST((NULL)['srid'] AS DECIMAL(38,0))")? {
        let srid = |o: &Outcome| match o {
            Outcome::Shape { srid, .. } => Ok(format!("CAST({srid} AS DECIMAL(38,0))")),
            _ => Ok("CAST(NULL AS DECIMAL(38,0))".to_owned()),
        };
        return Ok(Some((
            lookup(&site, "DECIMAL(38,0)", srid)?,
            DuckdbType::Decimal {
                precision: MAX_DECIMAL_PRECISION,
                scale: 0,
            },
        )));
    }
    if matches_formula(&tree, "(NULL IS NULL)")? {
        let present = lookup(&site, "BOOLEAN", |o| {
            Ok(matches!(o, Outcome::Malformed)
                .to_string()
                .to_ascii_uppercase())
        })?;
        return Ok(Some((
            format!(
                "CASE WHEN {} IS NULL THEN TRUE ELSE {present} END",
                site.column
            ),
            DuckdbType::Boolean,
        )));
    }
    let checked = format!(
        "list_bool_and(list_transform({}, lambda w: {}))",
        members("(NULL)['wkt']"),
        valid_member()
    );
    let valid = |o: &Outcome| match o {
        Outcome::Shape { kind, points, .. } => {
            Ok(validity(kind, points)?.to_string().to_ascii_uppercase())
        }
        Outcome::Malformed => Ok("CAST(NULL AS BOOLEAN)".to_owned()),
    };
    if matches_formula(&tree, &checked)? {
        return Ok(Some((
            lookup(&site, "BOOLEAN", valid)?,
            DuckdbType::Boolean,
        )));
    }
    if matches_formula(&tree, &format!("({checked} IS NULL)"))? {
        return Ok(Some((
            format!("({} IS NULL)", lookup(&site, "BOOLEAN", valid)?),
            DuckdbType::Boolean,
        )));
    }
    Err(literal_only())
}
