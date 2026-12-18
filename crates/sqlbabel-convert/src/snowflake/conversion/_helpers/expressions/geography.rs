//! GEOGRAPHY joins vertices with the shorter great-circle arc, even on a constant-latitude edge.

use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::INVALID_AZIMUTH_ARGUMENT;
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::geometry::{
    bounds, coordinates, valid_member,
};
use crate::snowflake::conversion::_helpers::support::scope::Emitted;

/// The spherical centroid points along the sum of unit edge normals weighted by arc length.
fn rectangle_latitude() -> &'static str {
    "list_transform([list_transform(p,lambda xy: [cos(radians(xy[2]))*cos(radians(xy[1])),cos(radians(xy[2]))*sin(radians(xy[1])),sin(radians(xy[2]))]::DOUBLE[3])],lambda v: \
     list_transform([list_transform([1,2,3,4],lambda i: list_transform([array_cross_product(v[i],v[i+1])],lambda n: \
     list_transform([array_distance(v[i],v[i+1])/2],lambda t: list_transform(n,lambda a: a*asin(t)/(t*sqrt(1-t*t))))[1])[1])],lambda edges: \
     list_transform([list_transform([1,2,3],lambda j: list_sum(list_transform(edges,lambda e: e[j])))],lambda c: \
     degrees(atan2(sign(c[1])*c[3],sqrt(c[1]*c[1]+c[2]*c[2]))))[1])[1])[1]"
}

/// For a collection with one polygon, lower-dimensional components have zero area weight.
pub(super) fn centroid(reader: &str, input: &str, guard: &str) -> Emitted {
    let xy = "-?[0-7]?[0-9] -?[0-7]?[0-9]";
    let line = format!("LINESTRING[(]{xy},{xy}[)]");
    let polygon = format!("POLYGON[(][(]{xy}(,{xy}){{4}}[)][)]");
    let collection = format!("GEOMETRYCOLLECTION[(]{polygon},{line},POINT[(]{xy}[)][)]");
    let points = coordinates("w");
    let rectangle = bounds("w");
    let (segment, area) = if matches!(reader, "ST_X") {
        ("(p[1][1]+p[2][1])/2", "(b[1]+b[3])/2")
    } else {
        ("0", rectangle_latitude())
    };
    let shape = format!(
        "list_transform([upper({input})], lambda s: CASE WHEN s IS NULL THEN NULL \
         WHEN regexp_full_match(s,'{collection}') AND len(list_distinct({members}))=2 THEN regexp_extract(s,'{polygon}') \
         WHEN regexp_full_match(s,'{line}|{polygon}') THEN s ELSE CAST({guard} AS VARCHAR) END)[1]",
        members = coordinates(&format!("regexp_extract(s,'{line}')"))
    );
    Emitted::new(
        format!(
            "list_transform([{shape}],lambda w: CASE WHEN w IS NULL THEN NULL ELSE list_transform([{points}],lambda p: CASE \
         WHEN len(p)=2 AND p[1]<>p[2] AND p[1][2]=0 AND p[2][2]=0 THEN {segment} \
         WHEN len(p)=5 THEN list_transform([{rectangle}],lambda b: CASE WHEN b IS NOT NULL THEN {area} END)[1] ELSE {guard} END)[1] END)[1]::DOUBLE"
        ),
        SnowflakeType::Float,
    )
}

/// Nested axial diamonds differing at one tip attain their distance between corresponding tips.
pub(super) fn hausdorff(left: &str, right: &str) -> Emitted {
    let axis = "[1-7]?[1-9]|[1-7]0";
    let diamond =
        format!("POLYGON[(][(]-({axis}) 0,0 ({axis}),({axis}) 0,0 -({axis}),-({axis}) 0[)][)]");
    let point = "POINT[(]-?[0-7]?[0-9] -?[0-7]?[0-9][)]";
    let points = coordinates("w");
    let metres = distance("p[1]", "q[1]");
    let guard = raised("Expected two points or axial diamonds differing at most at one tip");
    Emitted::new(
        format!(
            "list_transform([[upper({left}),upper({right})]],lambda shapes: CASE WHEN shapes[1] IS NULL OR shapes[2] IS NULL THEN NULL ELSE \
         list_transform([list_transform(shapes,lambda w: CASE WHEN regexp_full_match(w,'{point}|{diamond}') THEN {points} ELSE CAST({guard} AS HUGEINT[][]) END)],lambda vertices: \
         list_transform([vertices[1]],lambda p: list_transform([vertices[2]],lambda q: CASE \
         WHEN len(p) = 1 AND len(q) = 1 THEN degrees(({metres}) / 6371010) \
         WHEN len(p)=5 AND len(q)=5 AND p[1]=p[5] AND q[1]=q[5] AND len(list_filter([1,2,3,4],lambda i: p[i] <> q[i])) <= 1 \
         THEN list_max(list_transform([1,2,3,4],lambda i: list_distance(p[i]::DOUBLE[],q[i]::DOUBLE[]))) ELSE {guard} END)[1])[1])[1] END)[1]"
        ),
        SnowflakeType::Float,
    )
}

/// Integrate the upper or lower envelope of tan(latitude) = k cos(longitude - midpoint) between edge crossings.
pub(super) fn aggregate_area(name: &str, input: &str) -> Emitted {
    let guard = raised("Expected up to eight geography rectangles with an equatorial base");
    let x = "[0-7]?[0-9]([.][0-9])?";
    let ring = format!("POLYGON[(][(]{x} 0,{x} 0,{x} [1-9],{x} [1-9],{x} 0[)][)]");
    let arc = format!(
        "list_transform([upper({input})],lambda w: CASE WHEN w IS NULL THEN NULL WHEN regexp_full_match(w,'{ring}') THEN \
         list_transform([list_transform(string_split(w[10:-3],','),lambda xy: string_split(xy,' ')::DOUBLE[])],lambda p: CASE \
         WHEN p[1] = p[5] AND p[1][1] < p[2][1] AND p[2][1] = p[3][1] AND p[3][2] = p[4][2] AND p[4][1] = p[1][1] THEN \
         [radians(p[1][1]),radians(p[2][1]),radians((p[1][1] + p[2][1])/2),tan(radians(p[3][2]))/cos(radians(p[2][1] - p[1][1])/2)] \
         ELSE {guard} END)[1] ELSE {guard} END)[1]"
    );
    let (nulls, skip, pick) = match name {
        "ST_UNION_AGG" => ("FALSE", "len(active)=0", "list_max"),
        _ => (
            "len(items) <> list_count(items)",
            "len(active) < len(arcs)",
            "list_min",
        ),
    };
    let cuts = "list_sort(list_distinct(flatten(list_transform(arcs,lambda a: list_concat([a[1],a[2]],list_transform(arcs,lambda b: \
        atan((b[4] * cos(b[3]) - a[4] * cos(a[3]))/nullif(a[4] * sin(a[3]) - b[4] * sin(b[3]),0))))))))";
    let integral = |end: &str| format!("asin(e[4] * sin({end} - e[3])/sqrt(1+e[4] * e[4]))");
    let sql = format!(
        "list_transform([list({arc})],lambda items: CASE WHEN items IS NULL OR list_count(items)=0 OR {nulls} THEN NULL WHEN len(items)>8 THEN {guard} ELSE \
         list_transform([list_distinct(items)],lambda arcs: list_transform([{cuts}],lambda cuts: \
         list_transform([list_sum(list_transform(range(1,len(cuts)),lambda i: list_transform([(cuts[i] + cuts[i+1])/2],lambda mid: \
         list_transform([list_filter(arcs,lambda a: mid BETWEEN a[1] AND a[2])],lambda active: CASE WHEN {skip} THEN 0 ELSE \
         list_transform([{pick}(list_transform(active,lambda a: row(a[4] * cos(mid-a[3]),a)))[2]],lambda e: {right} - {left})[1] END)[1])[1]))],lambda total: \
         CASE WHEN total>0 THEN total*pow(6371010,2) ELSE {guard} END)[1])[1])[1] END)[1]",
        right = integral("cuts[i+1]"),
        left = integral("cuts[i]")
    );
    Emitted::new(sql, SnowflakeType::Float)
}

/// Keep rectangles within one hemisphere. A single short arc may cross the antimeridian.
pub(super) fn domain(single: &str, polygon: bool, allow_invalid: bool) -> String {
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

/// A radius of 6371010 m reproduces Snowflake’s documented equatorial degree (111195.101177484 m) and square degree (12364036567.0764 m²).
fn distance(a: &str, b: &str) -> String {
    format!(
        "12742020 * asin(sqrt(least(1.0, pow(sin(radians({b}[2] - {a}[2])/2),2) + cos(radians({a}[2])) * cos(radians({b}[2])) * pow(sin(radians({b}[1] - {a}[1])/2),2))))"
    )
}

/// Integrate each horizontal great-circle edge against the equator. Meridian edges contribute zero.
fn surface(name: &str, unsupported: &str) -> String {
    let valid = valid_member();
    let (shape, measure) = match name {
        "ST_AREA" => ("POLYGON(", "abs(list_sum(list_transform(range(1,len(p)),lambda i: atan(tan(radians(p[i+1][1]-p[i][1])/2)*sin(radians(p[i][2])))))) * 2 * pow(6371010,2)".to_owned()),
        _ => {
            let shape = if matches!(name, "ST_LENGTH") { "LINESTRING(" } else { "POLYGON(" };
            let edge = distance("p[i]", "p[i+1]");
            (shape, format!("list_sum(list_transform(range(1,len(p)),lambda i: {edge}))"))
        }
    };
    format!(
        "CASE WHEN NOT ({valid}) THEN {unsupported} WHEN starts_with(w,'{shape}') THEN {measure} ELSE 0 END"
    )
}

/// A two-vertex arc with equal endpoint latitudes reaches its other latitude extreme halfway along it.
fn extent(name: &str, unsupported: &str) -> String {
    let (op, limit) = match name {
        "ST_XMIN" | "ST_YMIN" => ("least", -180),
        _ => ("greatest", 180),
    };
    let (axis, value) = match name {
        "ST_XMIN" | "ST_XMAX" => (1, format!("IF(dx > 180, {limit}, {op}(p[1][1],p[2][1]))")),
        _ => (
            2,
            format!(
                "CASE WHEN p[1][2] = p[2][2] THEN {op}(p[1][2],degrees(atan(tan(radians(p[1][2]))/cos(radians(least(dx,360-dx))/2)))) ELSE {unsupported} END"
            ),
        ),
    };
    format!(
        "CASE WHEN starts_with(w,'POINT(') THEN p[1][{axis}] WHEN len(p) = 2 THEN list_transform([abs(p[1][1]-p[2][1])],lambda dx: CASE WHEN dx = 180 THEN {unsupported} ELSE {value} END)[1] ELSE {unsupported} END"
    )
}

pub(super) fn measure(name: &str, sql: &str) -> Emitted {
    let points = coordinates("w");
    let unsupported = raised("Outside the supported spherical measurement domain");
    let value = match name {
        "ST_AREA" | "ST_LENGTH" | "ST_PERIMETER" => surface(name, &unsupported),
        _ => extent(name, &unsupported),
    };
    Emitted::new(
        format!(
            "list_transform([({sql})['wkt']],lambda w: CASE WHEN w IS NULL THEN NULL ELSE list_transform([{points}],lambda p: ({value})::DOUBLE)[1] END)[1]"
        ),
        SnowflakeType::Float,
    )
}

/// Along the arc, tan(latitude) scales by cos(longitude - midpoint) / cos(half span). Guard near-ties, but compare meridians and the equator exactly.
fn contains(name: &str, unsupported: &str) -> String {
    let strict = matches!(name, "ST_CONTAINS" | "ST_WITHIN");
    let op = if strict { "<" } else { "<=" };
    let invert = if matches!(name, "ST_DISJOINT") {
        "NOT"
    } else {
        ""
    };
    let valid = valid_member();
    format!(
        "CASE WHEN NOT starts_with(w,'POLYGON(') OR NOT starts_with(z,'POINT(') OR NOT ({valid}) THEN {unsupported} ELSE \
        list_transform([least(p[1][1],p[3][1])],lambda west: list_transform([greatest(p[1][1],p[3][1])],lambda east: \
        list_transform([least(p[1][2],p[3][2])],lambda south: list_transform([greatest(p[1][2],p[3][2])],lambda north: \
        {invert} (CASE WHEN b[1] < west OR b[1] > east THEN FALSE WHEN b[1] IN (west,east) THEN NOT {strict} AND b[2] BETWEEN south AND north ELSE \
        list_transform([tan(radians(b[2])) * cos(radians(east-west)/2) / cos(radians(b[1]-(east+west)/2))],lambda y: \
        CASE WHEN b[2] <> 0 AND least(abs(y-tan(radians(south))),abs(y-tan(radians(north)))) < 1e-12 THEN {unsupported} \
        ELSE tan(radians(south)) {op} y AND y {op} tan(radians(north)) END)[1] END))[1])[1])[1])[1] END"
    )
}

pub(super) fn relation(name: &str, left: &str, right: &str) -> Emitted {
    let unsupported = raised("Outside the supported spherical relation domain");
    let (value, kind) = match name {
        "ST_DISTANCE" => {
            let d = distance("a", "b");
            (
                format!("CASE WHEN len(p)=1 AND len(q)=1 THEN {d} ELSE {unsupported} END"),
                SnowflakeType::Float,
            )
        }
        "ST_AZIMUTH" => {
            let wrong = raised(&tagged_message(
                INVALID_AZIMUTH_ARGUMENT,
                "Expected two points",
            ));
            (
                format!(
                    "CASE WHEN len(p)<>1 OR len(q)<>1 THEN {wrong} WHEN a=b THEN {unsupported} ELSE \
                atan2(sin(radians(b[1]-a[1])) * cos(radians(b[2])), cos(radians(a[2])) * sin(radians(b[2])) - sin(radians(a[2])) * cos(radians(b[2])) * cos(radians(b[1]-a[1]))) + IF(b[1]<a[1],2*pi(),0) END"
                ),
                SnowflakeType::Float,
            )
        }
        _ => (contains(name, &unsupported), SnowflakeType::Boolean),
    };
    let p = coordinates("w");
    let q = coordinates("z");
    Emitted::new(
        format!(
            "list_transform([({left})['wkt']],lambda w: list_transform([({right})['wkt']],lambda z: CASE WHEN w IS NULL OR z IS NULL THEN NULL ELSE \
        list_transform([{p}],lambda p: list_transform([{q}],lambda q: list_transform([p[1]],lambda a: list_transform([q[1]],lambda b: {value})[1])[1])[1])[1] END)[1])[1]"
        ),
        kind,
    )
}
