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
use sqlbabel_blocks::temporal::main::truncate_timestamp_to_date::truncate_timestamp_to_date;
use sqlbabel_blocks::variants::main::json_array_contains::json_array_contains;
use sqlbabel_blocks::variants::main::json_array_size::json_array_size;
use sqlbabel_blocks::weekdays::main::weekday_shift::weekday_shift;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::cells::cell_decoder;
use crate::duckdb::conversion::_helpers::databricks::checked_maps;
use crate::duckdb::conversion::_helpers::databricks::expressions::{
    expression, guard_failure, name, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::json_types::site;
use crate::duckdb::conversion::_helpers::databricks::moments::{formula, same};
use crate::duckdb::conversion::constants::{
    FOLLOWING_DIRECTION, LIST_RULE, PRECEDING_DIRECTION, QUOTIENT_SITE_DIGITS, STEP_HOLES,
    TEMPORAL_RULE, TIMESTAMP_DIGITS,
};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

type Scalar = (String, DuckdbType);
type Bound<'a> = [Option<&'a Value>; STEP_HOLES.len()];

const CELL_GUARD: &str = "Expected a valid H3 cell";
const CHILD_LEVELS_GUARD: &str = "Expected at most two H3 child levels";
pub(super) const RESOLUTION_GUARD: &str = "sqlbabel:100415#?: Invalid H3 target resolution";
const CONTAINS_GUARD: &str = "json_fidelity#?: ARRAY_CONTAINS comparing decimal or nested values";
const DISK_GUARD: &str = "Unproven H3 grid traversal";
const POLYGON_GUARD: &str = "Expected a small triangular or rectangular H3 polygon";

fn hole(template: &Value) -> Option<usize> {
    let column = template.get("column")?;
    if !column["table"].is_null() {
        return None;
    }
    let Ok(label) = name(&column["name"]) else {
        return None;
    };
    STEP_HOLES.iter().position(|hole| *hole == label)
}

/// `bound` extended so that `node` matches `template`, or None when it cannot.
fn bind<'a>(node: &'a Value, template: &Value, bound: Bound<'a>) -> Option<Bound<'a>> {
    if let Some(index) = hole(template) {
        return match bound[index] {
            Some(earlier) => same(earlier, node).then_some(bound),
            None => {
                let mut next = bound;
                next[index] = Some(node);
                Some(next)
            }
        };
    }
    match (node, template) {
        (Value::Object(x), Value::Object(y)) if x.len() == y.len() => {
            x.iter().try_fold(bound, |next, (k, v)| match y.get(k) {
                Some(_) if matches!(k.as_str(), "span") => Some(next),
                Some(w) => bind(v, w, next),
                None => None,
            })
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .try_fold(bound, |next, (v, w)| bind(v, w, next)),
        (Value::String(x), Value::String(y)) => (x == y || identified(x, y)).then_some(bound),
        _ => (node == template).then_some(bound),
    }
}

/// Whether `text` is the template's `<tag>#?: <message>` raise with its site identified.
fn identified(text: &str, template: &str) -> bool {
    let Some((tag, message)) = template.split_once("#?: ") else {
        return false;
    };
    text.strip_prefix(tag)
        .and_then(|rest| rest.strip_prefix('#'))
        .and_then(|rest| rest.split_at_checked(QUOTIENT_SITE_DIGITS))
        .is_some_and(|(id, rest)| {
            id.bytes().all(|b| b.is_ascii_hexdigit()) && rest.strip_prefix(": ") == Some(message)
        })
}

/// The operands `node` gives a reader block whose formula over `STEP_HOLES` is `template`.
pub(super) fn operands<'a>(node: &'a Value, template: &str) -> Result<Option<Bound<'a>>, Refusal> {
    let expected = formula(template)?;
    if expected.is_null() {
        return Ok(None);
    }
    Ok(bind(node, &expected, [None; STEP_HOLES.len()]))
}

/// A date operand, reading the reader's timestamp truncation as a Databricks DATE cast.
fn date_operand(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    for digits in 0..=TIMESTAMP_DIGITS {
        let template = truncate_timestamp_to_date(STEP_HOLES[0], digits, &ProvenanceLog::default());
        if let Some([Some(stamp), ..]) = operands(node, &template)?
            && let (sql, DuckdbType::Timestamp) = expression(stamp, input, log)?
        {
            return Ok(Some(format!("CAST({sql} AS DATE)")));
        }
    }
    Ok(match expression(node, input, log)? {
        (sql, DuckdbType::Date) => Some(sql),
        _ => None,
    })
}

/// The date operand of the reader's weekday shift `node`, when it is one.
pub(super) fn weekday_date(node: &Value) -> Result<Option<&Value>, Refusal> {
    for direction in [FOLLOWING_DIRECTION, PRECEDING_DIRECTION] {
        let template = weekday_shift(STEP_HOLES[0], STEP_HOLES[1], direction, STEP_HOLES[2]);
        if let Some([date @ Some(_), ..]) = operands(node, &template)? {
            return Ok(date);
        }
    }
    Ok(None)
}

/// NEXT_DAY and PREVIOUS_DAY as the reader's weekday shift, on Databricks' NEXT_DAY.
pub(super) fn weekday(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    for direction in [FOLLOWING_DIRECTION, PRECEDING_DIRECTION] {
        let template = weekday_shift(STEP_HOLES[0], STEP_HOLES[1], direction, STEP_HOLES[2]);
        let Some([Some(date), Some(day), Some(invalid), _]) = operands(node, &template)? else {
            continue;
        };
        let Some(message) = guard_failure(invalid)? else {
            return Ok(None);
        };
        let Some(date) = date_operand(date, input, log)? else {
            return Ok(None);
        };
        let (day, DuckdbType::Varchar | DuckdbType::Null) = expression(day, input, log)? else {
            return Ok(None);
        };
        let (message, _) = expression(message, input, log)?;
        let _rule = log.rule(TEMPORAL_RULE);
        let start = if direction == FOLLOWING_DIRECTION {
            "a.d".to_owned()
        } else {
            "DATE_SUB(a.d, 8)".to_owned()
        };
        return Ok(Some((
            format!(
                "TRANSFORM(ARRAY(NAMED_STRUCT('d', {date}, 'w', LOWER(LEFT(LTRIM({day}), 2)))), a -> \
                CASE WHEN a.d IS NULL OR a.w IS NULL THEN NULL \
                WHEN NOT ARRAY_CONTAINS(ARRAY('mo', 'tu', 'we', 'th', 'fr', 'sa', 'su'), a.w) \
                THEN CAST(RAISE_ERROR({message}) AS DATE) ELSE NEXT_DAY({start}, a.w) END)[0]"
            ),
            DuckdbType::Date,
        )));
    }
    Ok(None)
}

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
        || operands(node, &beyond_levels(STEP_HOLES[0]))?.is_some()
        || checked_maps::canonical(node)?
    {
        return Ok(true);
    }
    let ordered = h3_ordered_json(STEP_HOLES[0], STEP_HOLES[1]);
    match operands(node, &ordered)? {
        Some([Some(cells), ..]) => canonical_json(cells),
        _ => Ok(false),
    }
}

/// Whether `node` is a reader H3 cell list of hex strings (true) or of integers (false).
fn cell_strings(node: &Value) -> Result<Option<bool>, Refusal> {
    for (strings, _, template) in h3_templates() {
        if operands(node, &template)?.is_some() {
            return Ok(Some(strings));
        }
    }
    for ((strings, ..), _, template) in polygon_templates() {
        if operands(node, &template)?.is_some() {
            return Ok(Some(strings));
        }
    }
    for strings in [false, true] {
        if operands(node, &disk_template(strings))?.is_some() {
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
        let Some([Some(level), id, ..]) = operands(node, &template)? else {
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
    if operands(node, &beyond_levels(&source))?.is_none() {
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
            operands(node, &disk_template(strings))?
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
        let Some([Some(wkt), Some(level), invalid, overflow]) = operands(node, &template)? else {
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

/// ARRAY_CONTAINS over a reader H3 cell list, as native equality on the matching cell type.
pub(super) fn h3_contains(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    let [value, array, ..] = STEP_HOLES;
    let template = json_array_contains((value, array), &ProvenanceLog::default());
    let Some([Some(value), Some(array), ..]) = operands(node, &template)? else {
        return Ok(None);
    };
    let Some(strings) = cell_strings(array)? else {
        return Ok(None);
    };
    if !strings && let Some(contains) = checked_contains(node, (value, array), input, log)? {
        return Ok(Some(contains));
    }
    let wrapper = if strings {
        format!("to_json({})", STEP_HOLES[0])
    } else {
        format!(
            "json(CAST(CAST({} AS DECIMAL(18,0)) AS VARCHAR))",
            STEP_HOLES[0]
        )
    };
    let Some([Some(value), ..]) = operands(value, &wrapper)? else {
        return Ok(None);
    };
    let (value, ty) = expression(value, input, log)?;
    let (element, value) = match (strings, ty) {
        (true, DuckdbType::Varchar) => ("STRING", value),
        (false, DuckdbType::BIGINT) => ("BIGINT", value),
        (false, DuckdbType::Signed { .. } | DuckdbType::Unsigned { bits: 8 | 16 | 32 })
        | (false, DuckdbType::Decimal { scale: 0, .. }) => {
            ("BIGINT", format!("CAST({value} AS BIGINT)"))
        }
        _ => return Ok(None),
    };
    let (array, DuckdbType::Json) = expression(array, input, log)? else {
        return Ok(None);
    };
    let _rule = log.rule(LIST_RULE);
    Ok(Some((
        format!("ARRAY_CONTAINS(FROM_JSON({array}, 'ARRAY<{element}>'), {value})"),
        DuckdbType::Boolean,
    )))
}

/// A checked integer VARIANT in a cell list; integers outside -2^63..2^64-1 raise as doubles.
fn checked_contains(
    node: &Value,
    (value, array): (&Value, &Value),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    let [integer, tag, ..] = STEP_HOLES;
    let wrapper = format!(
        "sqlbabel.json_checked_v7({tag}, CAST(CAST({integer} AS VARCHAR) AS VARCHAR), false, \
         CAST([] AS VARCHAR[]), ['$'])"
    );
    let Some([Some(integer), Some(tag), ..]) = operands(value, &wrapper)? else {
        return Ok(None);
    };
    if tag["literal"]["value"]
        .as_str()
        .is_none_or(|text| site(tag) != Some(text))
    {
        return Ok(None);
    }
    let Some(message) = site_message(node, CONTAINS_GUARD) else {
        return Ok(None);
    };
    let (integer, DuckdbType::Decimal { scale: 0, .. } | DuckdbType::BIGINT) =
        expression(integer, input, log)?
    else {
        return Ok(None);
    };
    let (array, DuckdbType::Json) = expression(array, input, log)? else {
        return Ok(None);
    };
    let _rule = log.rule(LIST_RULE);
    Ok(Some((
        format!(
            "TRANSFORM(ARRAY(NAMED_STRUCT('v', CAST({integer} AS DECIMAL(38,0)), \
             'a', FROM_JSON({array}, 'ARRAY<DECIMAL(38,0)>'))), p -> \
             CASE WHEN p.v IS NULL OR p.a IS NULL THEN NULL \
             WHEN p.v < -9223372036854775808 OR p.v > 18446744073709551615 \
             THEN CAST(RAISE_ERROR('{message}') AS BOOLEAN) \
             ELSE ARRAY_CONTAINS(p.a, p.v) END)[0]"
        ),
        DuckdbType::Boolean,
    )))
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
        let Some([Some(text), Some(guard), level, second]) = operands(node, &template)? else {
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
    let Some([Some(cells), Some(order), ..]) = operands(node, &template)? else {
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

/// ARRAY_SIZE of a JSON value: an array's length, and NULL for anything else.
pub(super) fn array_size(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    let template = json_array_size(STEP_HOLES[0], &ProvenanceLog::default());
    let Some([Some(value), ..]) = operands(node, &template)? else {
        return Ok(None);
    };
    let (value, DuckdbType::Json) = expression(value, input, log)? else {
        return Ok(None);
    };
    let _rule = log.rule(LIST_RULE);
    Ok(Some((
        format!("CAST(JSON_ARRAY_LENGTH({value}) AS DECIMAL(9,0))"),
        DuckdbType::Decimal {
            precision: 9,
            scale: 0,
        },
    )))
}
