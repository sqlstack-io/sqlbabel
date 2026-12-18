//! List-valued calls preserve order and distinguish a missing list from a missing element.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{cast_type, column, expression};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::lists::{element_type, list_call};
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, outside, refused_function, understood,
};
use crate::duckdb::conversion::constants::{DOUBLE_ZERO, LIST_RULE, MAX_ARRAY_SIZE};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType, Element};

type Scalar = (String, DuckdbType);

fn literal_list(row: &Value, index: usize) -> Option<Option<&[Value]>> {
    let cell = &row["select"]["expressions"][index]["alias"]["this"];
    let value = cell.get("cast").map_or(cell, |cast| &cast["this"]);
    if value.get("null").is_some() {
        return Some(None);
    }
    Some(Some(value["array"]["expressions"].as_array()?))
}

/// Only compare literal keys whose spelling preserves equality after the list cast.
fn keys(items: &[Value], ty: DuckdbType) -> Option<std::collections::BTreeSet<String>> {
    let mut distinct: std::collections::BTreeSet<String> = Default::default();
    for item in items {
        if item.get("null").is_some() {
            continue;
        }
        let value = item.get("neg").map_or(item, |n| &n["this"]);
        let text = value["literal"]["value"].as_str()?;
        let key = match (ty, value["literal"]["literal_type"].as_str()) {
            (DuckdbType::Varchar, Some("string")) => text.to_owned(),
            (DuckdbType::Signed { .. }, Some("number"))
                if text.bytes().all(|b| b.is_ascii_digit()) =>
            {
                text.trim_start_matches('0').to_owned()
            }
            (DuckdbType::Double, Some("number"))
                if text.len() <= f64::DIGITS as usize && !text.contains(['e', 'E']) =>
            {
                let Ok(n) = text.parse::<f64>() else {
                    return None;
                };
                if n == DOUBLE_ZERO && item.get("neg").is_some() {
                    return None;
                }
                n.to_string()
            }
            _ => return None,
        };
        distinct.insert(if item.get("neg").is_some() && !key.is_empty() {
            format!("-{key}")
        } else {
            key
        });
    }
    Some(distinct)
}

/// Check every UNION ALL arm. A set with at most one member exposes no traversal order.
pub(super) fn bounded_collection(
    node: &Value,
    with: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    let Some([cte]) = with["ctes"].as_array().map(Vec::as_slice) else {
        return Ok(None);
    };
    if input.generated.is_some()
        || input.relation.is_none()
        || with["recursive"].as_bool().unwrap_or_default()
    {
        return Ok(None);
    }
    let (left, right, width) = if let Some(cast) = node.get("cast")
        && let Ok(DuckdbType::Array { element, size }) = target_type(&cast["to"])
    {
        understood(cast, "cast", &["this", "to"])?;
        (&cast["this"], None, Some((element, size)))
    } else if let Ok((op, args)) = scalar(&node["function"]) {
        match (op.as_str(), args) {
            ("list_distinct" | "array_distinct", [a]) => (a, None, None),
            ("list_intersect" | "array_intersect", [a, b]) => (a, Some(b), None),
            _ => return Ok(None),
        }
    } else {
        return Ok(None);
    };
    let index = |arg: &Value| {
        let Ok((key, DuckdbType::List(element))) = column(&arg["column"], &input.columns) else {
            return None;
        };
        Some((input.columns.iter().position(|(k, _)| *k == key)?, element))
    };
    let Some((i, element)) = index(left) else {
        return Ok(None);
    };
    let other = if let Some(arg) = right {
        let Some((j, ty)) = index(arg) else {
            return Ok(None);
        };
        if ty != element {
            return Ok(None);
        }
        Some(j)
    } else {
        None
    };
    let mut rows = vec![&cte["this"]];
    while let Some(row) = rows.pop() {
        if let Some(union) = row.get("union") {
            rows.extend([&union["left"], &union["right"]]);
            continue;
        }
        let Some(items) = literal_list(row, i) else {
            return Ok(None);
        };
        let Some(items) = items else {
            continue;
        };
        if let Some((_, size)) = width {
            if items.len() != size as usize {
                return Ok(None);
            }
            continue;
        }
        let Some(mut set) = keys(items, element.get()) else {
            return Ok(None);
        };
        if let Some(j) = other {
            let Some(rhs) = literal_list(row, j) else {
                return Ok(None);
            };
            let Some(keys) = keys(rhs.unwrap_or_default(), element.get()) else {
                return Ok(None);
            };
            set.retain(|v| keys.contains(v));
        }
        if set.len() > 1 {
            return Ok(None);
        }
    }
    if let Some((target, size)) = width {
        if target != element {
            return Ok(None);
        }
        let _rule = log.rule(LIST_RULE);
        let (sql, _) = expression(left, input, log)?;
        return Ok(Some((sql, DuckdbType::Array { element, size })));
    }
    list_set("list", (left, right), input, log).map(Some)
}

/// A missing list contributes no elements, but a missing element keeps its position.
pub(super) fn zipped(
    args: &[Value],
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    let _rule = log.rule(LIST_RULE);
    let invalid = || {
        refused_function(
            "list_zip",
            "expected two lists and an optional literal truncation flag".to_owned(),
        )
    };
    let [left, right, rest @ ..] = args else {
        return Err(invalid());
    };
    let truncate = match rest {
        [] => false,
        [flag] => flag["boolean"]["value"].as_bool().ok_or_else(invalid)?,
        _ => return Err(invalid()),
    };
    let array = |node: &Value| {
        let (sql, ty) = expression(node, input, log)?;
        let DuckdbType::List(element) = ty else {
            return Err(invalid());
        };
        element_type(ty)?;
        Ok((format!("COALESCE({sql}, ARRAY())"), element))
    };
    let (a, first) = array(left)?;
    let (b, second) = array(right)?;
    let pairs = format!("ZIP_WITH({a}, {b}, (x, y) -> NAMED_STRUCT('element1', x, 'element2', y))");
    let sql = if truncate {
        format!("SLICE({pairs}, 1, LEAST(ARRAY_SIZE({a}), ARRAY_SIZE({b})))")
    } else {
        pairs
    };
    Ok((sql, DuckdbType::Pairs(first, second)))
}

/// DuckDB's hash-table traversal order is visible unless the consumer sorts or counts the set.
pub(super) fn set_consumer(
    outer: &str,
    inner: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    let count = match outer {
        "length" | "len" | "array_length" | "list_count" => true,
        "list_sort" | "list_reverse_sort" => false,
        _ => return Ok(None),
    };
    let (op, args) = scalar(inner)?;
    let (left, right) = match (op.as_str(), args) {
        ("list_distinct" | "array_distinct", [items]) => (items, None),
        ("list_intersect" | "array_intersect", [items, other]) => (items, Some(other)),
        _ => return Ok(None),
    };
    let (set, ty) = list_set(outer, (left, right), input, log)?;
    Ok(Some(if count {
        (
            format!("CAST(ARRAY_SIZE({set}) AS BIGINT)"),
            DuckdbType::BIGINT,
        )
    } else {
        (sorted(outer, &set, &[])?, ty)
    }))
}

pub(super) fn list_set(
    outer: &str,
    (left, right): (&Value, Option<&Value>),
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    let _rule = log.rule(LIST_RULE);
    let (sql, ty) = expression(left, input, log)?;
    if !matches!(ty, DuckdbType::List(_)) {
        return Err(outside(outer, "expected a list".to_owned()));
    }
    let other = if let Some(other) = right {
        let (rhs, right_ty) = expression(other, input, log)?;
        if ty != right_ty {
            return Err(outside(outer, "expected equal list types".to_owned()));
        }
        Some(format!("COALESCE(ARRAY_COMPACT({rhs}), ARRAY())"))
    } else {
        None
    };
    let set = if element_type(ty)? == DuckdbType::Double {
        double_set(&sql, other.as_deref())
    } else if let Some(other) = other {
        format!("ARRAY_INTERSECT(ARRAY_COMPACT({sql}), {other})")
    } else {
        format!("ARRAY_DISTINCT(ARRAY_COMPACT({sql}))")
    };
    Ok((set, ty))
}

/// Compare zeros as equal, retaining the first left-hand representative and its sign.
fn double_set(sql: &str, other: Option<&str>) -> String {
    let values = match other {
        None => format!("ARRAY_COMPACT({sql})"),
        Some(rhs) => format!(
            "GET(TRANSFORM(ARRAY(NAMED_STRUCT('xs', ARRAY_COMPACT({sql}), 'ys', {rhs})), p -> FILTER(p.xs, v -> ARRAY_CONTAINS(p.ys, v))), 0)"
        ),
    };
    format!(
        "AGGREGATE({values}, CAST(ARRAY() AS ARRAY<DOUBLE>), (seen, v) -> IF(ARRAY_CONTAINS(seen, v), seen, ARRAY_APPEND(seen, v)))"
    )
}

pub(super) fn list_operator(
    op: &str,
    left: Scalar,
    right: Scalar,
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    let (name, (sql, ty), arg) = match op {
        "&&" => ("list_has_any", left, right),
        "@>" => ("list_has_all", left, right),
        "<@" => ("list_has_all", right, left),
        "<->" => ("list_distance", left, right),
        "<=>" => ("list_cosine_distance", left, right),
        _ => return Err(outside("operator", "unsupported list operator".to_owned())),
    };
    list_call(name, (&sql, ty), &[arg], log)
}

/// DuckDB counts from one and includes the upper bound. Clip both ends before narrowing to Spark positions.
pub(super) fn list_slice(sql: &str, start: &str, end: &str, step: Option<&str>) -> String {
    let n = format!("CAST(ARRAY_SIZE({sql}) AS BIGINT)");
    let left =
        format!("GREATEST(0L, IF({start} < 0, {n} + {start}, LEAST({n} + 1, {start}) - 1L))");
    let right = format!("IF({end} < 0, {n} + {end} + 1L, LEAST({n}, {end}))");
    let slice = format!(
        "SLICE({sql}, CAST({left} + 1 AS INT), CAST(GREATEST(0L, {right} - {left}) AS INT))"
    );
    let selected = step.map_or_else(
        || slice.clone(),
        |s| format!("FILTER({slice}, (x, i) -> i % {s} = 0)"),
    );
    format!("IF({start} IS NULL OR {end} IS NULL, NULL, {selected})")
}

fn sorted(name: &str, sql: &str, args: &[Scalar]) -> Result<String, Refusal> {
    match (name, args) {
        ("list_sort", []) => Ok(format!("ARRAY_SORT({sql})")),
        ("list_reverse_sort", []) => Ok(format!("SORT_ARRAY({sql}, FALSE)")),
        ("list_sort", [(order, _)]) => match order.as_str() {
            "'ASC'" => Ok(format!("ARRAY_SORT({sql})")),
            "'DESC'" => Ok(format!("SORT_ARRAY({sql}, FALSE)")),
            _ => Err(refused_function(name, "expected ASC or DESC".to_owned())),
        },
        ("list_sort", [(order, _), (nulls, _)])
            if matches!((order.as_str(), nulls.as_str()), ("'ASC'", "'NULLS FIRST'")) =>
        {
            Ok(format!("SORT_ARRAY({sql}, TRUE)"))
        }
        _ => Err(refused_function(
            name,
            "unsupported list ordering".to_owned(),
        )),
    }
}

/// SEQUENCE is inclusive and rejects a step pointing away from its endpoint.
fn series(name: &str, args: &[Scalar]) -> Result<Scalar, Refusal> {
    let invalid = || {
        outside(
            name,
            "expected one to three signed integer arguments".to_owned(),
        )
    };
    if !args
        .iter()
        .all(|(_, ty)| matches!(ty, DuckdbType::Signed { .. }))
    {
        return Err(invalid());
    }
    let (start, end, step) = match args {
        [(end, _)] => ("0L", end.as_str(), "1L"),
        [(start, _), (end, _)] => (start.as_str(), end.as_str(), "1L"),
        [(start, _), (end, _), (step, DuckdbType::INTEGER)] => {
            (start.as_str(), end.as_str(), step.as_str())
        }
        _ => return Err(invalid()),
    };
    let (up, down, last) = if matches!(name, "range") {
        (
            "<",
            ">",
            format!("CAST({end} AS BIGINT) - IF({step} > 0, 1L, -1L)"),
        )
    } else {
        ("<=", ">=", format!("CAST({end} AS BIGINT)"))
    };
    let sql = format!(
        "CASE WHEN {start} IS NULL OR {end} IS NULL OR {step} IS NULL THEN NULL WHEN ({step} > 0 AND {start} {up} {end}) OR ({step} < 0 AND {start} {down} {end}) THEN SEQUENCE(CAST({start} AS BIGINT), {last}, CAST({step} AS BIGINT)) ELSE ARRAY() END"
    );
    Ok((sql, DuckdbType::list_of(DuckdbType::BIGINT)))
}

/// Keep the inputs outside the lambdas so a column named like a parameter cannot be captured.
fn select(sql: &str, other: &str, mask: bool) -> String {
    let selected = if mask {
        "TRANSFORM(FILTER(ZIP_WITH(p.items, p.indices, (v, keep) -> NAMED_STRUCT('v', v, 'keep', keep)), x -> x.keep), x -> x.v)"
    } else {
        "TRANSFORM(p.indices, i -> IF(i > 0, GET(p.items, i - 1), NULL))"
    };
    format!(
        "GET(TRANSFORM(ARRAY(NAMED_STRUCT('items', {sql}, 'indices', {other})), p -> CASE WHEN p.items IS NULL OR p.indices IS NULL THEN NULL WHEN EXISTS(p.indices, i -> i IS NULL) THEN RAISE_ERROR('NULL list index') ELSE {selected} END), 0)"
    )
}

pub(super) fn collection_call(
    name: &str,
    args: &[Scalar],
    raw: &[Value],
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    use DuckdbType::{List, Null, Signed};
    let Some((first, ty)) = args.first() else {
        return Ok(None);
    };
    if matches!(name, "range" | "generate_series") {
        let _rule = log.rule(LIST_RULE);
        return series(name, args).map(Some);
    }
    if matches!(
        name,
        "list_value" | "list_pack" | "unpivot_list" | "array_value"
    ) && args.iter().all(|(_, t)| t == ty || *t == Null)
        && !matches!(ty, List(_) | Null)
    {
        let _rule = log.rule(LIST_RULE);
        let result = if matches!(name, "array_value") {
            let invalid =
                || refused_function(name, "expected a fixed array of scalar values".to_owned());
            if args.len() as u64 > MAX_ARRAY_SIZE {
                return Err(invalid());
            }
            DuckdbType::Array {
                element: Element::of(*ty).ok_or_else(invalid)?,
                size: args.len() as u32,
            }
        } else {
            DuckdbType::list_of(*ty)
        };
        element_type(result)?;
        let values = args
            .iter()
            .map(|(x, _)| x.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Ok(Some((format!("ARRAY({values})"), result)));
    }
    let (sql, ty, rest) = match (name, args) {
        ("list_prepend", [item, (sql, ty @ List(_))]) => (sql, *ty, std::slice::from_ref(item)),
        (_, [(_, List(_)), rest @ ..]) => (first, *ty, rest),
        _ => return Ok(None),
    };
    let element = element_type(ty)?;
    let _rule = log.rule(LIST_RULE);
    let body = match (name, rest) {
        ("list_select", [(indices, List(t))]) if t.get() == DuckdbType::INTEGER => {
            select(sql, indices, false)
        }
        ("list_where", [(mask, List(t))]) if t.get() == DuckdbType::Boolean => {
            select(sql, mask, true)
        }
        ("list_reverse" | "array_reverse", []) => format!("REVERSE({sql})"),
        ("array_pop_back", []) => format!("SLICE({sql}, 1, GREATEST(0, ARRAY_SIZE({sql}) - 1))"),
        ("array_pop_front", []) => format!("SLICE({sql}, 2, ARRAY_SIZE({sql}))"),
        ("list_sort" | "list_reverse_sort", _) => sorted(name, sql, rest)?,
        (
            "list_append" | "array_push_back" | "list_prepend" | "array_push_front",
            [(item, value)],
        ) => {
            let result = match (element, *value) {
                (a, b) if a == b || b == Null => ty,
                (Signed { .. }, Signed { .. }) => DuckdbType::list_of(DuckdbType::BIGINT),
                _ => return Err(outside(name, "incompatible list element".to_owned())),
            };
            let values = format!("COALESCE({sql}, ARRAY())");
            let body = if matches!(name, "list_prepend" | "array_push_front") {
                format!("CONCAT(ARRAY({item}), {values})")
            } else {
                format!("CONCAT({values}, ARRAY({item}))")
            };
            return Ok(Some((body, result)));
        }
        ("list_concat" | "concat" | "array_concat", [_, ..])
            if args.iter().all(|(_, t)| *t == ty) =>
        {
            let lists = args
                .iter()
                .map(|(x, _)| format!("COALESCE({x}, ARRAY())"))
                .collect::<Vec<_>>()
                .join(", ");
            format!("CONCAT({lists})")
        }
        (
            "list_slice" | "array_slice",
            [(start, Signed { .. }), (end, Signed { .. }), step @ ..],
        ) => {
            let stride = match step {
                [] => None,
                [(value, Signed { .. })]
                    if raw[3]["literal"]["value"]
                        .as_str()
                        .is_some_and(|s| s.parse::<u32>().is_ok_and(|n| n > 0)) =>
                {
                    Some(value.as_str())
                }
                _ => {
                    return Err(outside(
                        name,
                        "expected a positive literal stride".to_owned(),
                    ));
                }
            };
            list_slice(sql, start, end, stride)
        }
        ("repeat", [(count, Signed { .. })]) => format!(
            "IF({sql} IS NULL OR {count} IS NULL, NULL, FLATTEN(ARRAY_REPEAT({sql}, CAST(IF(ARRAY_SIZE({sql}) = 0 OR {count} < 0, 0, {count}) AS INT))))"
        ),
        ("list_resize", [(count, Signed { .. }), fill @ ..]) => {
            let pad = match fill {
                [] => format!("CAST(NULL AS {})", cast_type(element, element)?),
                [(value, t)] if *t == element => value.clone(),
                _ => {
                    return Err(outside(
                        name,
                        "expected a fill of the list element type".to_owned(),
                    ));
                }
            };
            let size = format!("CAST(COALESCE({count}, 0) AS INT)");
            format!(
                "IF({sql} IS NULL, NULL, IF({size} <= ARRAY_SIZE({sql}), SLICE({sql}, 1, {size}), CONCAT({sql}, ARRAY_REPEAT({pad}, {size} - ARRAY_SIZE({sql})))) )"
            )
        }
        _ => return Ok(None),
    };
    Ok(Some((body, ty)))
}
pub(super) fn stepped_slice(
    sql: &str,
    slice: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let _rule = log.rule(LIST_RULE);
    let parts = understood(slice, "slice", &["this", "expression", "step", "end_dash"])?;
    let bound = |key, default: &str| match field(parts, key) {
        Value::Null => Ok(default.to_owned()),
        node => match expression(node, input, log)? {
            (value, DuckdbType::Signed { .. }) => Ok(value),
            _ => Err(outside("slice", "expected integer bounds".to_owned())),
        },
    };
    let step = field(parts, "step");
    if !step["literal"]["value"]
        .as_str()
        .is_some_and(|s| s.parse::<u32>().is_ok_and(|n| n > 0))
    {
        return Err(outside(
            "slice",
            "expected a positive literal stride".to_owned(),
        ));
    }
    Ok(list_slice(
        sql,
        &bound("this", "1L")?,
        &bound("expression", "-1L")?,
        Some(&bound("step", "1L")?),
    ))
}
