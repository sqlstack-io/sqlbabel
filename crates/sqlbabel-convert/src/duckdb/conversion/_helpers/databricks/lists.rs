//! Scalar consumers of DuckDB lists and fixed-length arrays.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{cast_type, column, expression};
use crate::duckdb::conversion::_helpers::databricks::reductions::{statistic, vector};
use crate::duckdb::conversion::_helpers::support::tree::{
    list, outside, refused_function, understood,
};
use crate::duckdb::conversion::constants::LIST_RULE;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

type Scalar = (String, DuckdbType);

/// DuckDB 2.0 grades a chunk with stable insertion sort below this pdqsort threshold.
const INSERTION_SORT_THRESHOLD: usize = 24;

/// Bound the lookup table emitted for uniform frequency distributions.
const ENTROPY_CARDINALITY: u32 = 32;

/// Equal frequencies make DuckDB's fused accumulation independent of hash iteration order.
fn uniform_entropy(compact: &str) -> String {
    let mut scores = vec!["0D".to_owned()];
    for count in 1..=ENTROPY_CARDINALITY {
        let n = f64::from(count);
        let score = (0..count).fold(0.0, |sum, _| (1.0 / n).mul_add(n.log2(), sum));
        scores.push(format!("{score:?}D"));
    }
    format!(
        "GET(TRANSFORM(ARRAY({compact}), v -> GET(TRANSFORM(ARRAY(ARRAY_DISTINCT(v)), d -> CASE WHEN v IS NULL THEN NULL WHEN ARRAY_SIZE(d) <= {ENTROPY_CARDINALITY} AND FORALL(d, x -> ARRAY_SIZE(FILTER(v, y -> y = x)) * CAST(ARRAY_SIZE(d) AS BIGINT) = ARRAY_SIZE(v)) THEN GET(ARRAY({}), ARRAY_SIZE(d)) ELSE RAISE_ERROR('Expected bounded uniform frequencies') END), 0)), 0)",
        scores.join(", ")
    )
}

fn list_size(cell: &Value) -> Option<usize> {
    let value = cell.get("cast").map_or(cell, |cast| &cast["this"]);
    if value.get("null").is_some() {
        return Some(0);
    }
    Some(value["array"]["expressions"].as_array()?.len())
}

pub(super) fn stable_column(node: &Value, index: usize) -> bool {
    let mut remaining = vec![node];
    let mut total = 0;
    while let Some(row) = remaining.pop() {
        if let Some(union) = row.get("union") {
            remaining.extend([&union["left"], &union["right"]]);
            continue;
        }
        let Some(size) = list_size(&row["select"]["expressions"][index]["alias"]["this"]) else {
            return false;
        };
        total += size;
        if total >= INSERTION_SORT_THRESHOLD {
            return false;
        }
    }
    true
}

pub(super) fn stable_grade(arg: &Value, input: &DatabricksInput) -> bool {
    if input.generated.is_some() || input.outer.is_some() {
        return false;
    }
    if let Some(key) = arg.get("column") {
        return column(key, &input.columns)
            .is_ok_and(|(name, _)| input.stable_grades.contains(&name));
    }
    input.columns.is_empty() && list_size(arg).is_some_and(|n| n < INSERTION_SORT_THRESHOLD)
}

pub(super) fn element_type(ty: DuckdbType) -> Result<DuckdbType, Refusal> {
    use DuckdbType::{Array, Boolean, Double, List, Varchar};
    if let List(element) | Array { element, .. } = ty
        && matches!(
            element.get(),
            Boolean | Double | DuckdbType::INTEGER | DuckdbType::BIGINT | Varchar
        )
    {
        return Ok(element.get());
    }
    Err(outside(
        "array",
        "expected a list of supported scalar elements".to_owned(),
    ))
}

pub(super) fn array(
    payload: &Value,
    target: Option<DuckdbType>,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    let _rule = log.rule(LIST_RULE);
    let fields = understood(payload, "array", &["expressions"])?;
    let items = list(fields, "expressions");
    if let Some(DuckdbType::Array { size, .. }) = target
        && items.len() != size as usize
    {
        return Err(outside(
            "array",
            "fixed array length does not match".to_owned(),
        ));
    }
    let mut element = target.map(element_type).transpose()?;
    let mut text_source = None;
    let mut cells: Vec<String> = Vec::new();
    for item in items {
        let (sql, ty) = expression(item, input, log)?;
        if ty == DuckdbType::Null {
            cells.push(sql);
            continue;
        }
        let expected = *element.get_or_insert(ty);
        if expected == DuckdbType::Varchar && *text_source.get_or_insert(ty) != ty {
            return Err(outside(
                "array",
                "mixed list elements need a common type".to_owned(),
            ));
        }
        if ty == expected {
            cells.push(sql);
        } else if target.is_some()
            && matches!(
                expected,
                DuckdbType::Double | DuckdbType::BIGINT | DuckdbType::Varchar
            )
        {
            cells.push(format!("CAST({sql} AS {})", cast_type(ty, expected)?));
        } else {
            return Err(outside(
                "array",
                "mixed list elements need a common type".to_owned(),
            ));
        }
    }
    let element = element.ok_or_else(|| outside("array", "give the list a type".to_owned()))?;
    let ty = target.unwrap_or_else(|| DuckdbType::list_of(element));
    let spelling = cast_type(ty, ty)?;
    Ok((
        format!("CAST(ARRAY({}) AS {spelling})", cells.join(", ")),
        ty,
    ))
}

pub(super) fn element_at(
    sql: &str,
    element: DuckdbType,
    (index, ty): &Scalar,
) -> Result<Scalar, Refusal> {
    if !matches!(ty, DuckdbType::Signed { .. } | DuckdbType::Null) {
        return Err(outside(
            "subscript",
            "expected an integer position".to_owned(),
        ));
    }
    Ok((
        format!(
            "TRY_ELEMENT_AT({sql}, CASE WHEN {index} BETWEEN -2147483647 AND 2147483647 THEN NULLIF(CAST({index} AS INT), 0) END)"
        ),
        element,
    ))
}

pub(super) fn list_call(
    name: &str,
    (sql, ty): (&str, DuckdbType),
    args: &[Scalar],
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    use DuckdbType::{Boolean, Double, Null, Signed, Varchar};
    let _rule = log.rule(LIST_RULE);
    let element = element_type(ty)?;
    let compact = format!("ARRAY_COMPACT({sql})");
    if matches!(
        name,
        "list_aggregate" | "list_aggr" | "array_aggregate" | "array_aggr"
    ) && let [(op, Varchar), rest @ ..] = args
    {
        match (op.as_str(), rest) {
            ("'string_agg'", [(separator, Varchar)])
                if element == Varchar && separator.starts_with('\'') =>
            {
                return Ok((
                    format!("IF(ARRAY_SIZE({compact}) = 0, NULL, ARRAY_JOIN({sql}, {separator}))"),
                    Varchar,
                ));
            }
            ("'max'" | "'min'" | "'sum'" | "'count'" | "'avg'", []) => {
                let aggregate = format!("list_{}", op.trim_matches('\''));
                return list_call(&aggregate, (sql, ty), &[], log);
            }
            _ => {}
        }
    }
    if args.is_empty()
        && matches!(element, Double | DuckdbType::INTEGER)
        && let Some(value) = statistic(name, &compact, element)
    {
        return Ok((value, Double));
    }
    if let [(right, other)] = args
        && element == Double
        && ty == *other
    {
        if matches!(name, "array_cross_product") && matches!(ty, DuckdbType::Array { size: 3, .. })
        {
            let pairs = format!("ZIP_WITH({sql}, {right}, (x, y) -> ARRAY_COMPACT(ARRAY(x, y)))");
            return Ok((
                format!(
                    "GET(TRANSFORM(ARRAY({pairs}), v -> TRANSFORM(v, (p, i) -> v[(i + 1) % 3][0] * v[(i + 2) % 3][1] - v[(i + 2) % 3][0] * v[(i + 1) % 3][1])), 0)"
                ),
                ty,
            ));
        }
        if let Some(value) = vector(name, sql, right, ty) {
            return Ok((value, Double));
        }
    }
    let size = |items: &str| {
        (
            format!("CAST(ARRAY_SIZE({items}) AS BIGINT)"),
            DuckdbType::BIGINT,
        )
    };
    let compatible = |other| {
        element == other
            || other == Null
            || matches!((element, other), (Signed { .. }, Signed { .. }))
    };
    let result = match (name, args) {
        ("list_entropy", []) => (uniform_entropy(&compact), Double),
        ("list_grade_up", [] | [(_, Varchar)]) => {
            let (before, after) = match args.first().map(|(sql, _)| sql.as_str()) {
                None | Some("'ASC'") => ("<", ">"),
                Some("'DESC'") => (">", "<"),
                _ => return Err(outside(name, "expected ASC or DESC".to_owned())),
            };
            let indexed = format!("TRANSFORM({sql}, (v, i) -> NAMED_STRUCT('v', v, 'i', i))");
            let comparator = format!(
                "(a, b) -> CASE WHEN a.v <=> b.v THEN a.i - b.i WHEN a.v IS NULL THEN 1 WHEN b.v IS NULL THEN -1 WHEN a.v {before} b.v THEN -1 WHEN a.v {after} b.v THEN 1 ELSE 0 END"
            );
            (
                format!("TRANSFORM(ARRAY_SORT({indexed}, {comparator}), p -> p.i + 1L)"),
                DuckdbType::list_of(DuckdbType::BIGINT),
            )
        }
        ("length" | "len" | "array_length", []) => size(sql),
        ("list_sum", []) if element == DuckdbType::INTEGER => (
            format!(
                "CAST(IF(ARRAY_SIZE({compact}) = 0, NULL, AGGREGATE({compact}, 0L, (a, x) -> a + x)) AS DECIMAL(38,0))"
            ),
            DuckdbType::Hugeint,
        ),
        ("list_count", []) => size(&compact),
        ("list_first", []) => (format!("GET({sql}, 0)"), element),
        ("list_last", []) => (format!("TRY_ELEMENT_AT({sql}, -1)"), element),
        ("list_any_value", []) => (format!("GET({compact}, 0)"), element),
        ("list_extract" | "array_extract" | "list_element", [index]) => {
            element_at(sql, element, index)?
        }
        ("list_position" | "array_indexof" | "array_position", [(x, other)])
            if compatible(*other) =>
        {
            let needle = cast_type(*other, if *other == Null { element } else { *other })?;
            (
                format!(
                    "CAST(NULLIF(IF({x} IS NULL, ARRAY_POSITION(TRANSFORM({sql}, item -> item IS NULL), TRUE), ARRAY_POSITION({sql}, CAST({x} AS {needle}))), 0) AS INT)"
                ),
                DuckdbType::INTEGER,
            )
        }
        ("list_contains" | "list_has" | "array_contains" | "contains", [(x, other)])
            if compatible(*other) =>
        {
            (
                format!(
                    "ARRAY_CONTAINS({compact}, CAST({x} AS {}))",
                    cast_type(*other, if *other == Null { element } else { *other })?
                ),
                Boolean,
            )
        }
        ("list_has_all" | "list_has_any", [(other, other_ty)]) if ty == *other_ty => {
            if matches!(name, "list_has_all") {
                (
                    format!("(ARRAY_SIZE(ARRAY_EXCEPT(ARRAY_COMPACT({other}), {compact})) = 0)"),
                    Boolean,
                )
            } else {
                (
                    format!("ARRAYS_OVERLAP({compact}, ARRAY_COMPACT({other}))"),
                    Boolean,
                )
            }
        }
        ("list_min" | "list_max", []) => {
            let op = if matches!(name, "list_min") {
                "ARRAY_MIN"
            } else {
                "ARRAY_MAX"
            };
            (format!("{op}({sql})"), element)
        }
        ("list_mode", []) => (
            format!(
                "GET(ARRAY_SORT(ARRAY_DISTINCT({compact}), (a, b) -> ARRAY_SIZE(FILTER({compact}, x -> x = b)) - ARRAY_SIZE(FILTER({compact}, x -> x = a))), 0)"
            ),
            element,
        ),
        (
            "list_bool_and" | "list_bool_or" | "list_bit_and" | "list_bit_or" | "list_bit_xor",
            [],
        ) => {
            let op = match (name, element) {
                ("list_bool_and", Boolean) => "AND",
                ("list_bool_or", Boolean) => "OR",
                ("list_bit_and", Signed { .. }) => "&",
                ("list_bit_or", Signed { .. }) => "|",
                ("list_bit_xor", Signed { .. }) => "^",
                _ => return Err(outside(name, "unsupported list element type".to_owned())),
            };
            let seed = cast_type(element, element)?;
            (
                format!(
                    "AGGREGATE({compact}, CAST(NULL AS {seed}), (a, b) -> IF(a IS NULL, b, a {op} b))"
                ),
                element,
            )
        }
        ("array_to_string", [(_, Varchar)]) | ("array_to_string_comma_default", [])
            if matches!(element, Varchar | Signed { .. } | Double) =>
        {
            let separator = args.first().map_or("','", |(value, _)| value.as_str());
            let strings = if element == Double {
                format!(
                    "TRANSFORM(CAST({sql} AS ARRAY<STRING>), s -> IF(s IS NULL OR (LENGTH(s) <= 15 AND s RLIKE '^-?[0-9]+[.][0-9]+$'), s, RAISE_ERROR('Expected a short fixed-point DOUBLE')))"
                )
            } else {
                format!("CAST({sql} AS ARRAY<STRING>)")
            };
            (
                format!(
                    "IF(ARRAY_SIZE({sql}) > 0 AND ARRAY_SIZE({compact}) = 0, NULL, ARRAY_JOIN({strings}, {separator}))"
                ),
                Varchar,
            )
        }
        ("list_string_agg", []) if matches!(element, Varchar | Signed { .. }) => (
            format!(
                "IF(ARRAY_SIZE({compact}) = 0, NULL, ARRAY_JOIN(CAST({sql} AS ARRAY<STRING>), ','))"
            ),
            Varchar,
        ),
        _ => {
            return Err(refused_function(
                name,
                format!("no Databricks list rule for these arguments to {name}"),
            ));
        }
    };
    Ok(result)
}
