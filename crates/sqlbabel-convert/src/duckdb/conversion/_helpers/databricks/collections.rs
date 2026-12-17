//! List-valued calls preserve order and distinguish a missing list from a missing element.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{cast_type, expression};
use crate::duckdb::conversion::_helpers::databricks::lists::{element_type, list_call};
use crate::duckdb::conversion::_helpers::support::tree::{
    field, outside, refused_function, understood,
};
use crate::duckdb::conversion::constants::LIST_RULE;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

type Scalar = (String, DuckdbType);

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
    if matches!(name, "list_value" | "list_pack" | "unpivot_list")
        && args.iter().all(|(_, t)| t == ty || *t == Null)
        && !matches!(ty, List(_) | Null)
    {
        let _rule = log.rule(LIST_RULE);
        let result = DuckdbType::list_of(*ty);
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
