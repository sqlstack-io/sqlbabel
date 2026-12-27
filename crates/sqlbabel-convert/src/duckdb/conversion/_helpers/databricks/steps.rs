//! Named reader steps: a reader block's own formula, matched with its operands left open.

use serde_json::Value;
use sqlbabel_blocks::h3::main::h3_ancestor::h3_ancestor;
use sqlbabel_blocks::h3::main::h3_cell_list::h3_cell_list;
use sqlbabel_blocks::h3::main::h3_compact_action::h3_compact_action;
use sqlbabel_blocks::h3::main::h3_grid_disk::h3_grid_disk;
use sqlbabel_blocks::h3::main::h3_ordered_cells::h3_ordered_cells;
use sqlbabel_blocks::h3::main::h3_ordered_json::h3_ordered_json;
use sqlbabel_blocks::h3::main::h3_polygon_cells::h3_polygon_cells;
use sqlbabel_blocks::h3::main::h3_uncompact_action::h3_uncompact_action;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::spatial::constants::{H3_COMPACT_CELLS, H3_WKT_COORD, LEVEL, PENTAGON_BASE};
use sqlbabel_blocks::spatial::main::decoded::decoded;
use sqlbabel_blocks::spatial::main::valid::valid;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::cells::cell_decoder;
use crate::duckdb::conversion::_helpers::databricks::checked_maps;
use crate::duckdb::conversion::_helpers::databricks::expressions::{
    expression, guard_failure, string_literal,
};
use crate::duckdb::conversion::_helpers::support::recognition::parsed_expression as formula;
use crate::duckdb::conversion::constants::LIST_RULE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};
use sqlbabel_blocks::steps::constants::STEP_HOLES;
use sqlbabel_blocks::steps::main::bound_operands::bound_operands;
use sqlbabel_blocks::steps::main::identified::identified;

type Scalar = (String, DuckdbType);

const CELL_GUARD: &str = "Expected a valid H3 cell";
const CHILD_LEVELS_GUARD: &str = "Expected at most two H3 child levels";
pub(super) const RESOLUTION_GUARD: &str = "sqlbabel:100415#?: Invalid H3 target resolution";
const DISK_GUARD: &str = "Unproven H3 grid traversal";
const POLYGON_GUARD: &str = "Expected a small triangular or rectangular H3 polygon";

/// The message SQL a reader guard raises, when `node` is one.
fn raised_text(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    let Some(message) = guard_failure(node)? else {
        return Ok(None);
    };
    Ok(Some(expression(message, input, log)?.0))
}

/// The reader's H3 cell-list formulas: (string cells, action index, template).
fn h3_templates() -> Vec<(bool, usize, String)> {
    let [text, guard, level, second] = STEP_HOLES;
    let native = H3_COMPACT_CELLS;
    let mut templates: Vec<(bool, usize, String)> = Vec::new();
    for strings in [false, true] {
        let actions = [
            h3_compact_action(native, guard),
            h3_compact_action(&h3_ordered_cells(native, second), guard),
            h3_uncompact_action(level, second, guard),
        ];
        for (index, action) in actions.iter().enumerate() {
            templates.push((strings, index, h3_cell_list(text, strings, action, guard)));
        }
    }
    templates
}

/// Whether the reader step yields JSON holding only integer or hex cell strings, kept verbatim.
pub(super) fn canonical_json(node: &Value) -> Result<bool, Refusal> {
    if cell_strings(node)?.is_some()
        || bound_operands(node, &formula(&beyond_levels(STEP_HOLES[0]))?).is_some()
        || checked_maps::canonical(node)?
    {
        return Ok(true);
    }
    let ordered = h3_ordered_json(STEP_HOLES[0], STEP_HOLES[1]);
    match bound_operands(node, &formula(&ordered)?) {
        Some([Some(cells), ..]) => canonical_json(cells),
        _ => Ok(false),
    }
}

/// Whether `node` is a reader H3 cell list of hex strings (true) or of integers (false).
fn cell_strings(node: &Value) -> Result<Option<bool>, Refusal> {
    for (strings, _, template) in h3_templates() {
        if bound_operands(node, &formula(&template)?).is_some() {
            return Ok(Some(strings));
        }
    }
    for ((strings, ..), _, template) in polygon_templates() {
        if bound_operands(node, &formula(&template)?).is_some() {
            return Ok(Some(strings));
        }
    }
    for strings in [false, true] {
        if bound_operands(node, &formula(&disk_template(strings))?).is_some() {
            return Ok(Some(strings));
        }
    }
    Ok(None)
}

fn disk_template(strings: bool) -> String {
    let [cell, radius, invalid, _] = STEP_HOLES;
    h3_grid_disk((cell, radius), strings, (invalid, &raised(DISK_GUARD)))
}

/// The reader's child list for a target beyond every level: NULL or a raise.
fn beyond_levels(source: &str) -> String {
    let body = format!(
        "CASE WHEN {} THEN CAST({} AS JSON) ELSE {} END",
        valid(),
        raised(RESOLUTION_GUARD),
        raised(CELL_GUARD)
    );
    decoded(source, &body)
}

/// The reader's H3 child reads, guarded as it guards them, on Databricks' H3_TOCHILDREN.
pub(super) fn h3_children(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    let Some(message) = site_message(node, RESOLUTION_GUARD) else {
        return Ok(None);
    };
    let cell = &node["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0];
    let Some((source, index)) = cell_decoder(cell, input, log)? else {
        return Ok(None);
    };
    let [target, member, ..] = STEP_HOLES;
    let invalid = raised(RESOLUTION_GUARD);
    let cell = raised(CELL_GUARD);
    let pentagon = format!("{PENTAGON_BASE} AND NOT regexp_matches(d,'[1-6]')");
    let id = format!("{member}::BIGINT");
    let reads = [
        (
            format!(
                "(CASE {target}-{LEVEL} WHEN 0 THEN 1 WHEN 1 THEN IF({pentagon},6,7) \
                 ELSE IF({pentagon},41,49) END)::DECIMAL(9,0)"
            ),
            DuckdbType::Decimal {
                precision: 9,
                scale: 0,
            },
        ),
        (
            format!(
                "{} AND {} = c",
                decoded(&id, &format!("{} AND {LEVEL} = {target}", valid())),
                h3_ancestor(&id, LEVEL)
            ),
            DuckdbType::Boolean,
        ),
    ];
    let message = string_literal(message);
    for (read, ty) in reads {
        let body = format!(
            "CASE WHEN {target} NOT BETWEEN {LEVEL} AND 15 THEN {invalid} \
             WHEN {target}-{LEVEL} > 2 THEN {} ELSE {read} END",
            raised(CHILD_LEVELS_GUARD)
        );
        let template = decoded(
            &source,
            &format!("CASE WHEN {} THEN {body} ELSE {cell} END", valid()),
        );
        let Some([Some(level), id, ..]) = bound_operands(node, &formula(&template)?) else {
            continue;
        };
        let Some(text) = level["literal"]["value"].as_str() else {
            return Ok(None);
        };
        let Ok(level) = text.parse::<u8>() else {
            return Ok(None);
        };
        let children = format!("H3_TOCHILDREN(c, {level})");
        let call = match (ty, id) {
            (DuckdbType::Boolean, Some(id)) => {
                let (id, DuckdbType::BIGINT) = expression(id, input, log)? else {
                    return Ok(None);
                };
                format!("ARRAY_CONTAINS({children}, {id})")
            }
            _ => format!("CAST(SIZE({children}) AS DECIMAL(9,0))"),
        };
        let _rule = log.rule(LIST_RULE);
        return Ok(Some((
            format!(
                "TRANSFORM(ARRAY({index}), c -> CASE WHEN c IS NULL THEN NULL \
                 WHEN NOT H3_ISVALID(c) THEN RAISE_ERROR('{CELL_GUARD}') \
                 WHEN {level} NOT BETWEEN H3_RESOLUTION(c) AND 15 THEN RAISE_ERROR({message}) \
                 WHEN {level} - H3_RESOLUTION(c) > 2 THEN RAISE_ERROR('{CHILD_LEVELS_GUARD}') \
                 ELSE {call} END)[0]"
            ),
            ty,
        )));
    }
    if bound_operands(node, &formula(&beyond_levels(&source))?).is_none() {
        return Ok(None);
    }
    let _rule = log.rule(LIST_RULE);
    Ok(Some((
        format!(
            "TRANSFORM(ARRAY({index}), c -> CASE WHEN c IS NULL THEN NULL \
             WHEN NOT H3_ISVALID(c) THEN CAST(RAISE_ERROR('{CELL_GUARD}') AS STRING) \
             ELSE CAST(RAISE_ERROR({message}) AS STRING) END)[0]"
        ),
        DuckdbType::Json,
    )))
}

/// The reader's checked grid disk within two steps, on Databricks' native k-ring.
pub(super) fn h3_disk(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    for strings in [false, true] {
        let Some([Some(cell), Some(radius), Some(invalid), _]) =
            bound_operands(node, &formula(&disk_template(strings))?)
        else {
            continue;
        };
        let Some(invalid) = raised_text(invalid, input, log)? else {
            return Ok(None);
        };
        let integer = |ty: &DuckdbType| {
            matches!(
                ty,
                DuckdbType::Signed { .. }
                    | DuckdbType::Unsigned { bits: 8 | 16 | 32 }
                    | DuckdbType::Decimal { scale: 0, .. }
            )
        };
        let (cell, cell_type) = expression(cell, input, log)?;
        let (radius, radius_type) = expression(radius, input, log)?;
        if !integer(&cell_type) || !integer(&radius_type) {
            return Ok(None);
        }
        let ring = if strings {
            "TRANSFORM(H3_KRING(p.c, CAST(p.k AS INT)), i -> H3_H3TOSTRING(i))"
        } else {
            "H3_KRING(p.c, CAST(p.k AS INT))"
        };
        let guard = string_literal(DISK_GUARD);
        let _rule = log.rule(LIST_RULE);
        return Ok(Some((
            format!(
                "TRANSFORM(ARRAY(NAMED_STRUCT('c', CAST({cell} AS BIGINT), 'k', {radius})), p -> CASE WHEN p.c IS NULL OR p.k IS NULL THEN NULL \
                WHEN p.k < 0 THEN CAST(RAISE_ERROR({invalid}) AS STRING) WHEN p.k > 2 THEN CAST(RAISE_ERROR({guard}) AS STRING) \
                ELSE TO_JSON({ring}) END)[0]"
            ),
            DuckdbType::Json,
        )));
    }
    Ok(None)
}

/// The reader's polygon fills: (string cells, coverage, crossing allowed), attempt, template.
fn polygon_templates() -> Vec<((bool, bool, bool), bool, String)> {
    let [wkt, level, invalid, overflow] = STEP_HOLES;
    let guard = raised(POLYGON_GUARD);
    let mut templates: Vec<((bool, bool, bool), bool, String)> = Vec::new();
    for strings in [false, true] {
        for coverage in [false, true] {
            for allow in [false, true] {
                for attempt in [false, true] {
                    let raises = if attempt {
                        ("NULL", "NULL")
                    } else {
                        (invalid, overflow)
                    };
                    let kind = (strings, coverage, allow);
                    let template =
                        h3_polygon_cells((wkt, level), kind, (&guard, raises.0, raises.1));
                    templates.push((kind, attempt, template));
                }
            }
        }
    }
    templates
}

/// The reader's small-polygon H3 fill or coverage, TRY forms included, on Databricks' polyfill.
pub(super) fn h3_polygon(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    for ((strings, coverage, allow), attempt, template) in polygon_templates() {
        let Some([Some(wkt), Some(level), invalid, overflow]) =
            bound_operands(node, &formula(&template)?)
        else {
            continue;
        };
        let (wkt, DuckdbType::Varchar) = expression(wkt, input, log)? else {
            return Ok(None);
        };
        let (level, DuckdbType::INTEGER | DuckdbType::BIGINT) = expression(level, input, log)?
        else {
            return Ok(None);
        };
        let raise = |message: &str| format!("CAST(RAISE_ERROR({message}) AS STRING)");
        let (invalid, overflow) = match (attempt, invalid, overflow) {
            (true, None, None) => ("NULL".to_owned(), "NULL".to_owned()),
            (false, Some(invalid), Some(overflow)) => {
                match (
                    raised_text(invalid, input, log)?,
                    raised_text(overflow, input, log)?,
                ) {
                    (Some(invalid), Some(overflow)) => (raise(&invalid), raise(&overflow)),
                    _ => continue,
                }
            }
            _ => return Ok(None),
        };
        let guard = raise(&string_literal(POLYGON_GUARD));
        let fill = match (coverage, strings) {
            (false, false) => "H3_POLYFILLASH3",
            (false, true) => "H3_POLYFILLASH3STRING",
            (true, false) => "H3_COVERASH3",
            (true, true) => "H3_COVERASH3STRING",
        };
        let coordinate = H3_WKT_COORD;
        let shape = string_literal(&format!(
            r"\APOLYGON\(\({coordinate} {coordinate}(,{coordinate} {coordinate}){{3,4}}\)\)\z"
        ));
        let coordinate = string_literal(coordinate);
        let allow = if allow { "TRUE" } else { "FALSE" };
        let _rule = log.rule(LIST_RULE);
        return Ok(Some((
            format!(
                "TRANSFORM(ARRAY({wkt}), w -> CASE WHEN w IS NULL THEN NULL WHEN NOT w RLIKE {shape} THEN {guard} ELSE \
                TRANSFORM(ARRAY(TRANSFORM(REGEXP_EXTRACT_ALL(w, {coordinate}, 0), s -> CAST(s AS DOUBLE))), v -> \
                TRANSFORM(ARRAY(FILTER(v, (e, i) -> i % 2 = 0)), x -> TRANSFORM(ARRAY(FILTER(v, (e, i) -> i % 2 = 1)), y -> \
                CASE WHEN v[0] <> ELEMENT_AT(v, -2) OR v[1] <> ELEMENT_AT(v, -1) \
                OR NOT (ARRAY_MIN(y) >= -80 AND ARRAY_MAX(y) <= 80 AND ARRAY_MIN(x) >= -170 AND ARRAY_MAX(x) <= 170) THEN {guard} \
                WHEN {allow} AND SIZE(v) = 10 AND v[0] = v[6] AND v[2] = v[4] AND v[1] = v[5] AND v[3] = v[7] AND v[0] <> v[2] AND v[1] <> v[3] THEN NULL \
                WHEN NOT (CASE WHEN SIZE(v) = 8 THEN (v[2] - v[0]) * (v[5] - v[1]) <> (v[4] - v[0]) * (v[3] - v[1]) \
                ELSE v[0] = v[6] AND v[2] = v[4] AND v[1] = v[3] AND v[5] = v[7] AND v[0] <> v[2] AND v[1] <> v[5] END) THEN {guard} \
                WHEN {level} > 15 THEN {invalid} \
                WHEN {level} = 15 AND SIZE(v) = 10 AND ABS(v[0] - v[2]) BETWEEN 10 AND 30 AND ABS(v[1] - v[5]) BETWEEN 10 AND 30 THEN {overflow} \
                WHEN {level} > 9 OR ARRAY_MAX(x) - ARRAY_MIN(x) > 0.001 OR ARRAY_MAX(y) - ARRAY_MIN(y) > 0.001 THEN {guard} \
                ELSE TO_JSON({fill}(w, {level})) END)[0])[0])[0] END)[0]"
            ),
            DuckdbType::Json,
        )));
    }
    Ok(None)
}

/// The message in `node` that is the `<tag>#?: <message>` raise `template` with its site identified.
pub(super) fn site_message<'a>(node: &'a Value, template: &str) -> Option<&'a str> {
    match node {
        Value::Array(items) => items.iter().find_map(|item| site_message(item, template)),
        Value::Object(fields) => fields
            .values()
            .find_map(|item| site_message(item, template)),
        Value::String(text) => identified(text, template).then_some(text),
        _ => None,
    }
}

/// H3 cell lists the reader checks, then compacts or uncompacts, on Databricks' native H3 calls.
pub(super) fn h3_cells(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    for (strings, index, template) in h3_templates() {
        let Some([Some(text), Some(guard), level, second]) =
            bound_operands(node, &formula(&template)?)
        else {
            continue;
        };
        let (text, DuckdbType::Varchar) = expression(text, input, log)? else {
            return Ok(None);
        };
        let Some(guard) = raised_text(guard, input, log)? else {
            return Ok(None);
        };
        let second = match second {
            Some(node) => match raised_text(node, input, log)? {
                Some(message) => Some(message),
                None => return Ok(None),
            },
            None => None,
        };
        let (element, digits, resolution) = if strings {
            (
                "STRING",
                r#""[0-9a-f]{15}""#,
                "CAST(SHIFTRIGHT(CAST(CONV(c, 16, 10) AS BIGINT), 52) & 15 AS INT)",
            )
        } else {
            ("BIGINT", "[0-9]{18}", "CAST(SHIFTRIGHT(c, 52) & 15 AS INT)")
        };
        let cells = format!("ARRAY<{element}>");
        let raise = |message: &str| format!("CAST(RAISE_ERROR({message}) AS {cells})");
        let action = match (index, level, second.as_deref()) {
            (0, None, None) => format!(
                "WHEN SIZE(xs) = 2 THEN xs WHEN ARRAY_MIN(rs) <> ARRAY_MAX(rs) OR SIZE(xs) <> SIZE(ARRAY_DISTINCT(xs)) THEN {} ELSE H3_COMPACT(xs)",
                raise(&guard)
            ),
            (1, None, Some(order)) => format!(
                "WHEN SIZE(xs) = 2 THEN xs WHEN ARRAY_MIN(rs) <> ARRAY_MAX(rs) OR SIZE(xs) <> SIZE(ARRAY_DISTINCT(xs)) THEN {} ELSE TRANSFORM(ARRAY(H3_COMPACT(xs)), cells -> IF(SIZE(cells) > 1, {}, cells))[0]",
                raise(&guard),
                raise(order)
            ),
            (2, Some(level), Some(mixed)) => {
                let (level, DuckdbType::INTEGER | DuckdbType::BIGINT) =
                    expression(level, input, log)?
                else {
                    return Ok(None);
                };
                format!(
                    "WHEN {level} > 15 OR {level} < ARRAY_MAX(rs) THEN {} WHEN {level} - ARRAY_MIN(rs) > 2 THEN {} ELSE H3_UNCOMPACT(xs, {level})",
                    raise(mixed),
                    raise(&guard)
                )
            }
            _ => return Ok(None),
        };
        let shape = string_literal(&format!(r"\A\[ *{digits}( *, *{digits})* *\]\z"));
        let _rule = log.rule(LIST_RULE);
        return Ok(Some((
            format!(
                "TRANSFORM(ARRAY({text}), j -> CASE WHEN j IS NULL THEN NULL WHEN NOT j RLIKE {shape} THEN CAST(RAISE_ERROR({guard}) AS STRING) \
                    ELSE TRANSFORM(ARRAY(FROM_JSON(j, '{cells}')), xs -> TRANSFORM(ARRAY(TRANSFORM(xs, c -> {resolution})), rs -> \
                    TO_JSON(CASE WHEN SIZE(xs) > 64 OR NOT FORALL(xs, c -> H3_ISVALID(c)) THEN {} {action} END))[0])[0] END)[0]",
                raise(&guard)
            ),
            DuckdbType::Json,
        )));
    }
    Ok(None)
}

/// A JSON cell list the reader refuses to show in order, raising beside more than one cell.
pub(super) fn h3_ordered(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    let template = h3_ordered_json(STEP_HOLES[0], STEP_HOLES[1]);
    let Some([Some(cells), Some(order), ..]) = bound_operands(node, &formula(&template)?) else {
        return Ok(None);
    };
    let Some(order) = raised_text(order, input, log)? else {
        return Ok(None);
    };
    let (cells, DuckdbType::Json) = expression(cells, input, log)? else {
        return Ok(None);
    };
    let _rule = log.rule(LIST_RULE);
    Ok(Some((
        format!(
            "TRANSFORM(ARRAY({cells}), cells -> IF(JSON_ARRAY_LENGTH(cells) > 1, CAST(RAISE_ERROR({order}) AS STRING), cells))[0]"
        ),
        DuckdbType::Json,
    )))
}
