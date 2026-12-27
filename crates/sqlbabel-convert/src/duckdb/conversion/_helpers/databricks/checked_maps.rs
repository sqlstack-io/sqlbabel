//! The reader's checked text-keyed maps, on Databricks maps that keep the reader's guards.

use serde_json::Value;
use sqlbabel_blocks::maps::main::checked_map::checked_map;
use sqlbabel_blocks::maps::main::map_insert::map_insert;
use sqlbabel_blocks::maps::main::map_keep::map_keep;
use sqlbabel_blocks::maps::main::map_pick_array::map_pick_array;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::array_aggregates::sorted_json_array;
use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::json_containers::{checked, kind_cast};
use crate::duckdb::conversion::_helpers::databricks::json_types::{site, supported};
use crate::duckdb::conversion::_helpers::databricks::moments::matches_formula;
use crate::duckdb::conversion::_helpers::databricks::steps::site_message;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::recognition::parsed_expression as formula;
use crate::duckdb::conversion::_helpers::support::tree::{outside, understood};
use crate::duckdb::conversion::constants::{CARDINALITY, LIST_RULE, MAP_EXTRACT_VALUE};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};
use sqlbabel_blocks::steps::constants::STEP_HOLES;
use sqlbabel_blocks::steps::main::bound_operands::bound_operands;
use sqlbabel_blocks::steps::main::same::same;

/// The reader's map types, the Databricks type, and whether keys are whole numbers.
const MAP_KINDS: [(&str, &str, bool); 2] = [
    (
        "VARCHAR, DECIMAL(38,0)",
        "MAP<STRING, DECIMAL(38,0)>",
        false,
    ),
    ("DECIMAL(38,0), VARCHAR", "MAP<DECIMAL(38,0), STRING>", true),
];
/// Whole numbers DOUBLE holds exactly, so no two such keys sort as one.
const EXACT_DOUBLE_LIMIT: i128 = 1 << 53;
const DUPLICATE_GUARD: &str = "sqlbabel:100103#?: Duplicate field key";
const NULL_VALUE_GUARD: &str = "sqlbabel:220002#?: NULL value in non-nullable map";
const PICK_GUARD: &str = "MAP_PICK requires an array of text keys";
const NULL_GUARD: &str = "(CASE WHEN sqlbabel_step_0 THEN NULL ELSE sqlbabel_step_1 END)";

fn invalid() -> Refusal {
    outside(
        "map",
        "expected a checked map of text keys and whole-number values".to_owned(),
    )
}

/// A reader map step, its operands still DuckDB nodes.
enum Step<'a> {
    Built(Vec<(&'a Value, &'a Value)>, String, bool),
    Guarded(&'a Value, Box<Step<'a>>),
    Kept(Box<Step<'a>>, &'a [Value], bool),
    Inserted(Box<Step<'a>>, [&'a Value; 2], bool, [String; 2]),
    Picked(Box<Step<'a>>, &'a Value),
}

/// The JSON pointer of the first `hole` in `tree`.
fn hole_path(tree: &Value, hole: &Value) -> Option<String> {
    if same(tree, hole) {
        return Some(String::new());
    }
    let children: Vec<(String, &Value)> = match tree {
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v))
            .collect(),
        Value::Object(fields) => fields.iter().map(|(k, v)| (k.clone(), v)).collect(),
        _ => return None,
    };
    for (key, child) in children {
        if let Some(rest) = hole_path(child, hole) {
            let escaped = key.replace('~', "~0").replace('/', "~1");
            return Some(format!("/{escaped}{rest}"));
        }
    }
    None
}

/// The operands `node` gives `template`, a list hole `[hole]` taking a whole list, and `node` with every operand opened to its hole.
fn step<'a>(
    node: &'a Value,
    template: &str,
    lists: &[usize],
) -> Result<Option<(Vec<&'a Value>, Value)>, Refusal> {
    let tree = formula(template)?;
    if tree.is_null() {
        return Ok(None);
    }
    let mut opened = node.clone();
    let mut found: Vec<&Value> = Vec::new();
    for (index, name) in STEP_HOLES.iter().enumerate() {
        let hole = formula(name)?;
        let Some(mut path) = hole_path(&tree, &hole) else {
            break;
        };
        let replacement = if lists.contains(&index) {
            path = path.strip_suffix("/0").ok_or_else(invalid)?.to_owned();
            Value::Array(vec![hole])
        } else {
            hole
        };
        let Some(operand) = node.pointer(&path) else {
            return Ok(None);
        };
        if lists.contains(&index) && !operand.is_array() {
            return Ok(None);
        }
        *opened.pointer_mut(&path).ok_or_else(invalid)? = replacement;
        found.push(operand);
    }
    if bound_operands(&opened, &formula(template)?).is_none() {
        return Ok(None);
    }
    Ok(Some((found, opened)))
}

fn message(opened: &Value, template: &str) -> Result<String, Refusal> {
    site_message(opened, template)
        .map(str::to_owned)
        .ok_or_else(invalid)
}

/// The reader map step `node` is, or None when it is none.
fn parse(node: &Value) -> Result<Option<Step<'_>>, Refusal> {
    let [entries, ..] = STEP_HOLES;
    for (types, _, numeric) in MAP_KINDS {
        let Some((found, opened)) = step(node, &checked_map(entries, types), &[0])? else {
            continue;
        };
        let mut pairs: Vec<(&Value, &Value)> = Vec::new();
        for item in found[0].as_array().ok_or_else(invalid)? {
            let fields = understood(&item["tuple"], "tuple", &["expressions"])?;
            let [key, value] = fields["expressions"]
                .as_array()
                .map(Vec::as_slice)
                .ok_or_else(invalid)?
            else {
                return Err(invalid());
            };
            pairs.push((key, value));
        }
        let guard = message(&opened, DUPLICATE_GUARD)?;
        return Ok(Some(Step::Built(pairs, guard, numeric)));
    }
    if let Some((found, _)) = step(node, NULL_GUARD, &[])?
        && let Some(map) = parse(found[1])?
    {
        return Ok(Some(Step::Guarded(found[0], Box::new(map))));
    }
    let [map, keys, value, _] = STEP_HOLES;
    for pick in [true, false] {
        if let Some((found, _)) = step(node, &map_keep(map, keys, pick), &[1])?
            && let Some(base) = parse(found[0])?
        {
            let items = found[1].as_array().ok_or_else(invalid)?;
            return Ok(Some(Step::Kept(Box::new(base), items, pick)));
        }
    }
    if let Some((found, _)) = step(node, &map_pick_array(map, keys), &[])?
        && let Some(base) = parse(found[0])?
    {
        return Ok(Some(Step::Picked(Box::new(base), found[1])));
    }
    for update in [true, false] {
        let template = map_insert(map, keys, value, &update.to_string());
        if let Some((found, opened)) = step(node, &template, &[])?
            && let Some(base @ Step::Built(..)) = parse(found[0])?
        {
            let guards = [
                message(&opened, NULL_VALUE_GUARD)?,
                message(&opened, DUPLICATE_GUARD)?,
            ];
            return Ok(Some(Step::Inserted(
                Box::new(base),
                [found[1], found[2]],
                update,
                guards,
            )));
        }
    }
    Ok(None)
}

fn raise(message: &str, numeric: bool) -> String {
    let ty = MAP_KINDS
        .iter()
        .find(|(.., whole)| *whole == numeric)
        .map_or("", |(_, ty, _)| *ty);
    format!("CAST(RAISE_ERROR({}) AS {ty})", string_literal(message))
}

/// Whether the map `step` builds on has whole-number keys.
fn numeric(step: &Step<'_>) -> bool {
    match step {
        Step::Built(.., numeric) => *numeric,
        Step::Guarded(_, map) | Step::Kept(map, ..) | Step::Picked(map, _) => numeric(map),
        Step::Inserted(map, ..) => numeric(map),
    }
}

/// A whole-number literal key, through any casts.
fn whole_literal(node: &Value) -> Option<i128> {
    match node.get("cast") {
        Some(cast) => whole_literal(&cast["this"]),
        None => {
            let Ok(value) = node["literal"]["value"].as_str()?.parse::<i128>() else {
                return None;
            };
            Some(value)
        }
    }
}

/// A text literal of digits cast to DECIMAL(38,0), written as that whole number.
fn digits_key(node: &Value) -> Option<String> {
    let cast = node.get("cast")?;
    let Ok(DuckdbType::Decimal {
        precision: 38,
        scale: 0,
    }) = target_type(&cast["to"])
    else {
        return None;
    };
    let Ok(text) = literal(&cast["this"]) else {
        return None;
    };
    let Ok(value) = text.parse::<i128>() else {
        return None;
    };
    Some(format!("CAST({value} AS DECIMAL(38,0))"))
}

/// Whole-number keys DOUBLE orders as Databricks does: one computed key beside exact literals.
fn exact_keys(step: &Step<'_>) -> bool {
    match step {
        Step::Built(pairs, ..) => {
            let literals: Vec<i128> = pairs.iter().filter_map(|(k, _)| whole_literal(k)).collect();
            pairs.len() - literals.len() <= 1
                && literals.iter().all(|k| k.abs() < EXACT_DOUBLE_LIMIT)
        }
        Step::Guarded(_, map) => exact_keys(map),
        _ => false,
    }
}

fn text_key(node: &Value, input: &Input, log: &ProvenanceLog) -> Result<String, Refusal> {
    match expression(node, input, log)? {
        (sql, DuckdbType::Varchar) => Ok(sql),
        _ => Err(invalid()),
    }
}

fn whole(node: &Value, input: &Input, log: &ProvenanceLog) -> Result<String, Refusal> {
    match expression(node, input, log)? {
        (
            sql,
            DuckdbType::Decimal {
                precision: 38,
                scale: 0,
            },
        ) => Ok(sql),
        _ => Err(invalid()),
    }
}

/// Distinct literal keys cannot repeat, so only computed keys keep the reader's duplicate guard.
fn built(
    pairs: &[(&Value, &Value)],
    (guard, numeric): (&str, bool),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let mut keys: Vec<String> = Vec::new();
    let mut values: Vec<String> = Vec::new();
    let mut literals: Vec<String> = Vec::new();
    for (key, value) in pairs {
        if numeric {
            literals.extend(whole_literal(key).map(|k| k.to_string()));
            keys.push(match digits_key(key) {
                Some(sql) => sql,
                None => whole(key, input, log)?,
            });
            values.push(text_key(value, input, log)?);
        } else {
            if let Ok(text) = literal(key) {
                literals.push(text.to_owned());
            }
            keys.push(text_key(key, input, log)?);
            values.push(whole(value, input, log)?);
        }
    }
    let mut distinct = literals.clone();
    distinct.sort_unstable();
    distinct.dedup();
    if literals.len() == pairs.len() && distinct.len() == pairs.len() {
        let entries = keys
            .iter()
            .zip(&values)
            .map(|(k, v)| format!("{k}, {v}"))
            .collect::<Vec<_>>();
        return Ok(format!("MAP({})", entries.join(", ")));
    }
    let present = format!(
        "FILTER(ARRAY({}), babel_key -> babel_key IS NOT NULL)",
        keys.join(", ")
    );
    let entries = keys
        .iter()
        .zip(&values)
        .map(|(k, v)| format!("NAMED_STRUCT('key', {k}, 'value', {v})"))
        .collect::<Vec<_>>();
    Ok(format!(
        "CASE WHEN SIZE(ARRAY_DISTINCT({present})) < SIZE({present}) THEN {} ELSE MAP_FROM_ENTRIES(FILTER(ARRAY({}), babel_entry -> babel_entry.key IS NOT NULL)) END",
        raise(guard, numeric),
        entries.join(", ")
    ))
}

/// A closed JSON text and the keys it names, or None where the reader raises.
type KeyCase = (String, Option<Vec<String>>);

/// The keys each closed JSON text of the column `array` reads names, or None where the reader raises.
fn closed_keys(array: &Value, input: &Input) -> Result<(String, Vec<KeyCase>), Refusal> {
    let (relation, _) = input.relation.as_ref().ok_or_else(invalid)?;
    let tag = site(array).ok_or_else(invalid)?;
    let log = ProvenanceLog::default();
    for (key, values) in &input.text_values {
        let source = checked(tag, &format!("\"{relation}\".\"{key}\""));
        if !matches_formula(array, &kind_cast(&source, "ARRAY", &log))? {
            continue;
        }
        let mut cases: Vec<KeyCase> = Vec::new();
        for text in values {
            if !supported(text, false) {
                return Err(invalid());
            }
            let value: Value = serde_json::from_str(text).map_err(|_| invalid())?;
            let items = match value {
                Value::Array(items) => items,
                Value::Null => Vec::new(),
                other => vec![other],
            };
            let names = items
                .iter()
                .map(|item| item.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
                .filter(|_| !text.eq("null"));
            cases.push((text.clone(), names));
        }
        return Ok((format!("`{relation}`.`{key}`"), cases));
    }
    Err(invalid())
}

fn render(step: &Step<'_>, input: &Input, log: &ProvenanceLog) -> Result<String, Refusal> {
    match step {
        Step::Kept(map, ..) | Step::Picked(map, _) | Step::Inserted(map, ..) if numeric(map) => {
            Err(invalid())
        }
        Step::Picked(map, array) => {
            let m = render(map, input, log)?;
            let (column, cases) = closed_keys(array, input)?;
            let mut sql = format!("CASE {column}");
            for (text, names) in cases {
                let picked = match names {
                    None => raise(PICK_GUARD, false),
                    Some(names) if names.is_empty() => {
                        format!("MAP_FILTER({m}, (babel_key, babel_value) -> FALSE)")
                    }
                    Some(names) => format!(
                        "MAP_FILTER({m}, (babel_key, babel_value) -> babel_key IN ({}))",
                        names
                            .iter()
                            .map(|n| string_literal(n))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                };
                sql.push_str(&format!(" WHEN {} THEN {picked}", string_literal(&text)));
            }
            Ok(format!("{sql} ELSE {} END", raise(PICK_GUARD, false)))
        }
        Step::Built(pairs, guard, numeric) => built(pairs, (guard, *numeric), input, log),
        Step::Guarded(test, map) => {
            let (test, DuckdbType::Boolean) = expression(test, input, log)? else {
                return Err(invalid());
            };
            Ok(format!(
                "CASE WHEN {test} THEN NULL ELSE {} END",
                render(map, input, log)?
            ))
        }
        Step::Kept(map, keys, pick) => {
            let keys = keys
                .iter()
                .map(|k| text_key(k, input, log))
                .collect::<Result<Vec<_>, _>>()?;
            let keep = if *pick { "" } else { "NOT " };
            Ok(format!(
                "MAP_FILTER({}, (babel_key, babel_value) -> {keep}COALESCE(ARRAY_CONTAINS(ARRAY({}), babel_key), FALSE))",
                render(map, input, log)?,
                keys.join(", ")
            ))
        }
        Step::Inserted(map, [key, value], update, [null, duplicate]) => {
            let m = render(map, input, log)?;
            let k = text_key(key, input, log)?;
            let v = whole(value, input, log)?;
            let present = if *update {
                format!(
                    "TRANSFORM_VALUES({m}, (babel_key, babel_value) -> IF(babel_key = {k}, {v}, babel_value))"
                )
            } else {
                raise(duplicate, false)
            };
            Ok(format!(
                "CASE WHEN {k} IS NULL THEN NULL WHEN {v} IS NULL THEN {} WHEN ARRAY_CONTAINS(MAP_KEYS({m}), {k}) THEN {present} ELSE MAP_CONCAT({m}, MAP({k}, {v})) END",
                raise(null, false)
            ))
        }
    }
}

/// Keys the map can write: text literals or columns whose closed values are letters and digits.
fn plain_keys(step: &Step<'_>, input: &Input) -> Result<bool, Refusal> {
    let plain = |key: &Value| -> Result<bool, Refusal> {
        let alphanumeric = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric());
        if let Ok(text) = literal(key) {
            return Ok(alphanumeric(text));
        }
        let Some(column) = key.get("column") else {
            return Ok(false);
        };
        let (name, _) = bound_column(column, input)?;
        Ok(input
            .text_values
            .iter()
            .find(|(k, _)| *k == name)
            .is_some_and(|(_, values)| values.iter().all(|v| alphanumeric(v))))
    };
    Ok(match step {
        Step::Built(_, _, true) => true,
        Step::Built(pairs, ..) => pairs
            .iter()
            .map(|(k, _)| plain(k))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .all(|ok| ok),
        Step::Guarded(_, map) | Step::Kept(map, ..) | Step::Picked(map, _) => {
            plain_keys(map, input)?
        }
        Step::Inserted(map, [key, _], ..) => plain_keys(map, input)? && plain(key)?,
    })
}

/// The JSON reads the reader writes of a checked map: the map, its entries or its keys.
fn reads(call: &Value) -> Result<Option<(&'static str, Step<'_>)>, Refusal> {
    let Ok((name, [arg])) = scalar(call) else {
        return Ok(None);
    };
    if !matches!(name.as_str(), "to_json") {
        return Ok(None);
    }
    if let Some(map) = parse(arg)? {
        return Ok(Some(("map", map)));
    }
    for read in ["map_entries", "map_keys"] {
        if let Ok((inner, [map])) = scalar(&arg["function"])
            && inner == read
            && let Some(map) = parse(map)?
        {
            return Ok(Some((read, map)));
        }
    }
    Ok(None)
}

/// Whether `node` is a JSON read of a checked map, which Databricks writes as the VARIANT wrapper would.
pub(super) fn canonical(node: &Value) -> Result<bool, Refusal> {
    Ok(reads(&node["function"])?.is_some() || sorted_map(node)?.is_some())
}

/// The map whose keys `node` sorts as the reader's ARRAY_SORT of MAP_KEYS writes it.
fn sorted_map(node: &Value) -> Result<Option<Step<'_>>, Refusal> {
    let quiet = ProvenanceLog::default();
    let template = sorted_json_array(&kind_cast(STEP_HOLES[0], "ARRAY", &quiet), &quiet);
    let Some((found, _)) = step(node, &template, &[])? else {
        return Ok(None);
    };
    Ok(match reads(&found[0]["function"])? {
        Some(("map_keys", map)) => Some(map),
        _ => None,
    })
}

/// ARRAY_SORT of a checked map's keys, where DOUBLE and Databricks order the keys alike.
pub(super) fn sorted_keys(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some(map) = sorted_map(node)? else {
        return Ok(None);
    };
    if !plain_keys(&map, input)? || numeric(&map) && !exact_keys(&map) {
        return Err(invalid());
    }
    let _rule = log.rule(LIST_RULE);
    let m = render(&map, input, log)?;
    Ok(Some((
        format!("TO_JSON(ARRAY_SORT(MAP_KEYS({m})))"),
        DuckdbType::Json,
    )))
}

/// A JSON read of a checked map `call`; the map's keys sorted as the VARIANT wrapper sorts them.
pub(super) fn map_json(
    call: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some((read, map)) = reads(call)? else {
        return Ok(None);
    };
    if !plain_keys(&map, input)? || numeric(&map) && !matches!(read, "map_keys") {
        return Err(invalid());
    }
    let _rule = log.rule(LIST_RULE);
    let m = render(&map, input, log)?;
    let sql = match read {
        "map" => format!("TO_JSON(MAP_FROM_ENTRIES(ARRAY_SORT(MAP_ENTRIES({m}))))"),
        "map_entries" => format!("TO_JSON(MAP_ENTRIES({m}), MAP('ignoreNullFields', 'false'))"),
        _ => format!("TO_JSON(MAP_KEYS({m}))"),
    };
    Ok(Some((sql, DuckdbType::Json)))
}

/// The widest DECIMAL(p,0) a built text-keyed map `call` reads its values from, when every value is one.
pub(super) fn value_precision(call: &Value) -> Result<Option<u8>, Refusal> {
    let Ok((name, [arg, _])) = scalar(call) else {
        return Ok(None);
    };
    let (true, Some(Step::Built(pairs, _, false))) = (name == MAP_EXTRACT_VALUE, parse(arg)?)
    else {
        return Ok(None);
    };
    let mut widest = 0;
    for (_, value) in pairs {
        let inner = &value["cast"]["this"]["cast"]["to"];
        let Ok(DuckdbType::Decimal {
            precision,
            scale: 0,
        }) = target_type(inner)
        else {
            return Ok(None);
        };
        widest = widest.max(precision);
    }
    Ok(Some(widest))
}

/// MAP_SIZE of a checked map `call` as an INT count, or a text-keyed map's value at a text key.
pub(super) fn map_read(
    call: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Ok((name, [arg, rest @ ..])) = scalar(call) else {
        return Ok(None);
    };
    if !matches!(
        (name.as_str(), rest),
        (CARDINALITY, []) | (MAP_EXTRACT_VALUE, [_])
    ) {
        return Ok(None);
    }
    let Some(map) = parse(arg)? else {
        return Ok(None);
    };
    let _rule = log.rule(LIST_RULE);
    let m = render(&map, input, log)?;
    if let [key] = rest {
        if numeric(&map) {
            return Err(invalid());
        }
        let k = text_key(key, input, log)?;
        return Ok(Some((
            format!("{m}[{k}]"),
            DuckdbType::Decimal {
                precision: 38,
                scale: 0,
            },
        )));
    }
    Ok(Some((
        format!("CASE WHEN {m} IS NOT NULL THEN SIZE({m}) END"),
        DuckdbType::INTEGER,
    )))
}
