//! Guard native calls before DuckDB can turn an invalid argument into NULL.

use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::builtin;
use crate::snowflake::conversion::_helpers::support::scope::Emitted;
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::integer_literal;
use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::{H3_COORDINATES, H3_DISK, H3_LEVEL, H3_MIXED};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::h3::{index, number};
use crate::snowflake::conversion::_helpers::support::tree::function_construct;
use crate::snowflake::conversion::constants::H3_CONSTRUCTS;
use crate::snowflake::conversion::constants::H3_INDEX;

const POINT: &str = "H3_CELL_TO_POINT";
const BOUNDARY: &str = "H3_CELL_TO_BOUNDARY";

pub(super) fn unsupported(name: &str) -> Refusal {
    outside_conditions(
        function_construct(name),
        "expected supported H3 cells, geometry and literal grid levels".to_owned(),
    )
}

fn cell(node: &Value, site: Site<'_>) -> Result<(String, bool), Refusal> {
    let value = convert_expression(node, site)?;
    let text = match value.data_type {
        SnowflakeType::Varchar => true,
        SnowflakeType::Number { scale: 0, .. } => false,
        _ => return Err(unsupported("H3_IS_VALID_CELL")),
    };
    let guard = raised("Expected a valid H3 cell");
    let id = index(&value, text);
    Ok((
        format!(
            "list_transform([{id}],lambda c: IF(c IS NULL OR h3_is_valid_cell(c),c,{guard}))[1]"
        ),
        text,
    ))
}

/// Equal point or boundary text for the same valid cell requires no WKT reformatting.
pub(super) fn geometry_keys(
    left: &Value,
    right: &Value,
    site: Site<'_>,
) -> Result<Option<(Emitted, Emitted)>, Refusal> {
    let (Some([a]), Some([b])) = (
        builtin(left, "ST_ASWKT", site),
        builtin(right, "ST_ASWKT", site),
    ) else {
        return Ok(None);
    };
    for shape in [POINT, BOUNDARY] {
        if let (Some([x]), Some([y])) = (builtin(a, shape, site), builtin(b, shape, site)) {
            let _rule = site.context.log.rule(H3_INDEX);
            let (a, _) = cell(x, site)?;
            let (b, _) = cell(y, site)?;
            let guard = raised("H3 centres at different resolutions can coincide");
            let same = format!(
                "list_transform([[{a},{b}]],lambda p: CASE WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL WHEN h3_get_resolution(p[1])<>h3_get_resolution(p[2]) THEN {guard} ELSE p[1]=p[2] END)[1]"
            );
            return Ok(Some((
                Emitted::new(same, SnowflakeType::Boolean),
                Emitted::new("TRUE".to_owned(), SnowflakeType::Boolean),
            )));
        }
    }
    Ok(None)
}

fn spatial(name: &str, args: &[Value], site: Site<'_>) -> Result<Option<Emitted>, Refusal> {
    let [first, ..] = args else { return Ok(None) };
    let point = matches!(name, "ST_X" | "ST_Y" | "IS_NULL")
        .then(|| builtin(first, POINT, site))
        .flatten();
    let boundary = matches!(name, "ST_CONTAINS" | "ST_NPOINTS" | "IS_NULL")
        .then(|| builtin(first, BOUNDARY, site))
        .flatten();
    let Some([input]) = point.or(boundary) else {
        return Ok(None);
    };
    let _rule = site.context.log.rule(H3_INDEX);
    let (id, _) = cell(input, site)?;
    let (sql, ty) = match (name, args) {
        ("ST_X", [_]) => (format!("h3_cell_to_lng({id})"), SnowflakeType::Float),
        ("ST_Y", [_]) => (format!("h3_cell_to_lat({id})"), SnowflakeType::Float),
        ("ST_NPOINTS", [_]) => (
            format!("len(string_split(h3_cell_to_boundary_wkt({id}), ','))"),
            SnowflakeType::SpatialPointCount,
        ),
        ("ST_CONTAINS", [_, other]) if matches!(builtin(other,POINT,site),Some([centre]) if centre == input) => {
            (
                format!("IF(({id}) IS NULL,NULL,true)"),
                SnowflakeType::Boolean,
            )
        }
        ("IS_NULL", [_]) => (id, number(18)),
        _ => return Ok(None),
    };
    Ok(Some(Emitted::new(sql, ty)))
}

fn locate(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let (pair, res) = match args {
        [lat, lng, r] if name.starts_with("H3_LATLNG_") => {
            let lat = convert_expression(lat, site)?;
            let lng = convert_expression(lng, site)?;
            if ![lat.data_type, lng.data_type]
                .iter()
                .all(|ty| matches!(ty, SnowflakeType::Float | SnowflakeType::Number { .. }))
            {
                return Err(unsupported(name));
            }
            (format!("[({})::DOUBLE,({})::DOUBLE]", lat.sql, lng.sql), r)
        }
        [point, r] if name.starts_with("H3_POINT_") => {
            (super::h3_regions::coordinates(point, site)?, r)
        }
        _ => return Err(unsupported(name)),
    };
    let level = integer_literal(res)
        .filter(|n| *n <= i32::MAX as u64)
        .ok_or_else(|| unsupported(name))?;
    let text = name.ends_with("_STRING");
    let invalid = raised(&tagged_message(H3_COORDINATES, "Invalid H3 coordinates"));
    let range = raised(&tagged_message(H3_LEVEL, "Invalid H3 resolution"));
    let result = if text {
        format!("h3_latlng_to_cell_string(p[1],p[2],{level})")
    } else {
        format!("h3_latlng_to_cell(p[1],p[2],{level})::DECIMAL(18,0)")
    };
    let guard = raised("Unsupported H3 coordinates");
    Ok(Emitted::new(
        format!(
            "list_transform([{pair}],lambda p: CASE WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL WHEN {level}>15 THEN {range} WHEN NOT isfinite(p[1]) OR NOT isfinite(p[2]) THEN {invalid} WHEN abs(p[1])>90 OR abs(p[2])>540 THEN {guard} ELSE {result} END)[1]"
        ),
        if text {
            SnowflakeType::Varchar
        } else {
            number(18)
        },
    ))
}

fn grid(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [a, b] = args else {
        return Err(unsupported(name));
    };
    let (a, text) = cell(a, site)?;
    let try_call = name.starts_with("H3_TRY_");
    let guard = raised("Unproven H3 grid traversal");
    let (pair, body, ty) = if matches!(name, "H3_GRID_DISK") {
        let radius = convert_expression(b, site)?;
        if !matches!(radius.data_type, SnowflakeType::Number { scale: 0, .. }) {
            return Err(unsupported(name));
        }
        let invalid = raised(&tagged_message(H3_DISK, "Negative H3 radius"));
        let disk = as_cells("h3_grid_disk(p[1]::BIGINT,p[2]::INTEGER)", text);
        (
            format!("[{a},{}]", radius.sql),
            format!("WHEN p[2] <0 THEN {invalid} WHEN p[2] >2 THEN {guard} ELSE {disk}"),
            SnowflakeType::SemiStructured,
        )
    } else {
        let (b, other_text) = cell(b, site)?;
        if text != other_text {
            return Err(unsupported(name));
        }
        let mixed = if try_call {
            "NULL".to_owned()
        } else {
            raised(&tagged_message(H3_MIXED, "Different H3 resolutions"))
        };
        let (result, ty) = if name.ends_with("_PATH") {
            (
                as_cells("h3_grid_path_cells(p[1],p[2])", text),
                SnowflakeType::SemiStructured,
            )
        } else {
            (
                "h3_grid_distance(p[1],p[2])::DECIMAL(18,0)".to_owned(),
                number(18),
            )
        };
        let failure = if try_call { "NULL" } else { &guard };
        (
            format!("[{a},{b}]"),
            format!(
                "WHEN h3_get_resolution(p[1])<>h3_get_resolution(p[2]) THEN {mixed} WHEN h3_grid_distance(p[1],p[2]) IS NULL THEN {failure} WHEN h3_grid_distance(p[1],p[2])>2 THEN {guard} ELSE {result}"
            ),
            ty,
        )
    };
    Ok(Emitted::new(
        format!(
            "list_transform([{pair}],lambda p: CASE WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL {body} END)[1]"
        ),
        ty,
    ))
}

pub(super) fn as_cells(list: &str, text: bool) -> String {
    if text {
        format!("to_json(list_transform({list},lambda i: lower(hex(i))))")
    } else {
        format!("to_json({list})")
    }
}

/// Grid paths have a direction. Disks, compacted cells and polygon covers are sets.
pub(super) fn cell_set(name: &str) -> bool {
    name.starts_with("H3_")
        && (matches!(name, "H3_GRID_DISK")
            || name.contains("COMPACT_CELLS")
            || name.contains("COVERAGE")
            || name.contains("POLYGON_TO_CELLS"))
}

pub(super) fn read(name: &str, args: &[Value], site: Site<'_>) -> Result<Option<Emitted>, Refusal> {
    if !name.starts_with("H3_") {
        return spatial(name, args, site);
    }
    if !H3_CONSTRUCTS
        .iter()
        .any(|id| id.strip_prefix("fn:") == Some(name))
    {
        return Ok(None);
    }
    let _rule = site.context.log.rule(H3_INDEX);
    let ordered = cell_set(name) && !site.placement.order_free;
    if name.starts_with("H3_COMPACT_") {
        return super::h3_regions::compact(name, args, site).map(Some);
    }
    let site = site.order_free(false);
    let mut result = match name {
        "H3_LATLNG_TO_CELL"
        | "H3_LATLNG_TO_CELL_STRING"
        | "H3_POINT_TO_CELL"
        | "H3_POINT_TO_CELL_STRING" => locate(name, args, site)?,
        "H3_GRID_DISK"
        | "H3_GRID_DISTANCE"
        | "H3_TRY_GRID_DISTANCE"
        | "H3_GRID_PATH"
        | "H3_TRY_GRID_PATH" => grid(name, args, site)?,
        _ if name.contains("COMPACT_CELLS") => super::h3_regions::compact(name, args, site)?,
        _ if name.contains("COVERAGE") || name.contains("POLYGON_TO_CELLS") => {
            super::h3_regions::polygon(name, args, site)?
        }
        _ => return Ok(None),
    };
    if ordered {
        let guard = raised("H3 cell order requires a size or membership reader");
        result.sql = format!(
            "list_transform([{}],lambda cells: IF(json_array_length(cells)>1,{guard},cells))[1]",
            result.sql
        );
    }
    Ok(Some(result))
}
