//! Reconstruct the order of literal rows before reducing a distributed collection.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::column;
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::reductions::statistic;
use crate::duckdb::conversion::_helpers::support::tree::{field, list, outside, understood};
use crate::duckdb::conversion::constants::AGGREGATE_RULE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

type ResultColumn = (String, DuckdbType);

fn unsupported() -> Refusal {
    outside(
        "aggregate",
        "expected an ordered reduction over typed inline columns".to_owned(),
    )
}

fn sequence(input: &Input) -> Result<&str, Refusal> {
    for (key, values) in &input.numeric_values {
        if input.distinct.contains(key) && values.windows(2).all(|w| w[0] < w[1]) {
            return Ok(key);
        }
    }
    Err(unsupported())
}

fn gathered(key: &str, sql: &str) -> String {
    format!(
        "TRANSFORM(ARRAY_SORT(COLLECT_LIST(NAMED_STRUCT('k', `{key}` IS NULL, 'i', `{key}`, 'v', {sql}))), r -> r.v)"
    )
}

pub(super) fn ordered_list(call: &Value, input: &Input) -> Result<ResultColumn, Refusal> {
    let fields = understood(
        call,
        "aggregate_function",
        &["name", "args", "set_quantifier", "order_by"],
    )?;
    let ([arg], [term]) = (list(fields, "args"), list(fields, "order_by")) else {
        return Err(unsupported());
    };
    let op = field(fields, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let term = understood(term, "order_by", &["this", "explicit_asc"])?;
    let (key, order) = column(&field(term, "this")["column"], &input.columns)?;
    let (item, ty) = column(&arg["column"], &input.columns)?;
    if !matches!(op.as_str(), "list" | "array_agg")
        || !matches!(field(fields, "set_quantifier").as_str(), Some("none"))
        || !matches!(ty, DuckdbType::Signed { .. } | DuckdbType::Varchar)
        || !matches!(order, DuckdbType::Signed { .. } | DuckdbType::Varchar)
        || (key != item && !input.distinct.contains(&key))
    {
        return Err(unsupported());
    }
    let rows = gathered(&key, &format!("`{item}`"));
    Ok((
        format!("IF(COUNT(*) = 0, NULL, {rows})"),
        DuckdbType::list_of(ty),
    ))
}

fn finite(input: &Input, key: &str) -> bool {
    matches!(input.numeric_values.iter().find(|(k, _)| k == key), Some((_, values)) if values.iter().flatten().all(|x| x.is_finite()))
}

/// Bound every partial sum because cancellation can hide rounding in a DOUBLE fold.
pub(super) fn exact_integer_sum(input: &Input, key: &str) -> bool {
    let Some((_, rows)) = input.numeric_values.iter().find(|(name, _)| name == key) else {
        return false;
    };
    rows.iter().flatten().all(|x| x.trunc() == *x)
        && rows.iter().flatten().map(|v| v.abs()).sum::<f64>()
            < (1_u64 << f64::MANTISSA_DIGITS) as f64
}

pub(super) fn reduction(
    name: &str,
    call: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<ResultColumn>, Refusal> {
    use DuckdbType::{Double, Signed};
    if !matches!(
        name,
        "GROUPING_ID"
            | "REGR_AVGX"
            | "REGR_AVGY"
            | "REGR_SXX"
            | "REGR_SYY"
            | "ARG_MAX"
            | "ARG_MIN"
            | "ARG_MAX_NULL"
            | "ARG_MIN_NULL"
            | "ARG_MAX_NULLS_LAST"
            | "ARG_MIN_NULLS_LAST"
            | "AVG"
            | "FAVG"
            | "FSUM"
            | "SEM"
            | "VAR_SAMP"
            | "VAR_POP"
            | "STDDEV_SAMP"
            | "STDDEV_POP"
            | "PRODUCT"
            | "MAD"
            | "JSON_GROUP_ARRAY"
            | "MIN"
            | "MAX"
    ) {
        return Ok(None);
    }
    let _rule = log.rule(AGGREGATE_RULE);
    let (_, args) = scalar(call)?;
    let [arg, rest @ ..] = args else {
        return Err(unsupported());
    };
    if matches!(name, "MIN" | "MAX") && arg.get("column").is_none() {
        return Ok(None);
    }
    let (item, ty) = column(&arg["column"], &input.columns)?;
    if matches!(name, "MIN" | "MAX") && ty != Double {
        return Ok(None);
    }
    if name.starts_with("ARG_") {
        return extreme(name, (&item, ty), rest, input).map(Some);
    }
    if name.starts_with("REGR_") {
        return paired(name, (&item, ty), rest, input).map(Some);
    }
    if !rest.is_empty() {
        return Err(unsupported());
    }
    let value = format!("`{item}`");
    let result = match name {
        "GROUPING_ID" => (
            format!("CAST(GROUPING({value}) AS BIGINT)"),
            DuckdbType::BIGINT,
        ),
        "MIN" | "MAX" if finite(input, &item) => (format!("{name}({value})"), ty),
        "JSON_GROUP_ARRAY" if matches!(ty, Signed { .. }) && input.singleton_groups => {
            let rows = gathered(sequence(input)?, &value);
            (
                format!("IF(COUNT(*) = 0, NULL, TO_JSON({rows}))"),
                DuckdbType::Json,
            )
        }
        "AVG" if matches!(ty, Signed { .. }) && !exact_integer_sum(input, &item) => {
            return Err(outside(
                "avg",
                "integer sum may lose precision in DOUBLE".to_owned(),
            ));
        }
        _ if matches!(ty, Signed { .. } | Double) && finite(input, &item) => {
            let rows = gathered(sequence(input)?, &format!("CAST({value} AS DOUBLE)"));
            let values = format!("ARRAY_COMPACT({rows})");
            let sql = match name {
                "FAVG" | "FSUM" => compensated(name, &values),
                _ => statistic(
                    &format!("list_{}", name.to_ascii_lowercase()),
                    &values,
                    Double,
                )
                .ok_or_else(unsupported)?,
            };
            (sql, Double)
        }
        _ => return Err(unsupported()),
    };
    Ok(Some(result))
}

/// Regression functions take y first and discard the entire pair if either side is null.
fn paired(
    name: &str,
    (y, ty): (&str, DuckdbType),
    rest: &[Value],
    input: &Input,
) -> Result<ResultColumn, Refusal> {
    let [arg] = rest else {
        return Err(unsupported());
    };
    let (x, other) = column(&arg["column"], &input.columns)?;
    if ty != other
        || !matches!(ty, DuckdbType::Signed { .. } | DuckdbType::Double)
        || !finite(input, y)
        || !finite(input, &x)
    {
        return Err(unsupported());
    }
    let item = if name.ends_with('X') { &x } else { y };
    let pair = format!("IF(`{x}` IS NULL OR `{y}` IS NULL, NULL, CAST(`{item}` AS DOUBLE))");
    let rows = gathered(sequence(input)?, &pair);
    let values = format!("ARRAY_COMPACT({rows})");
    let sql = if name.starts_with("REGR_AVG") {
        statistic("list_avg", &values, DuckdbType::Double).ok_or_else(unsupported)?
    } else {
        let variance =
            statistic("list_var_pop", &values, DuckdbType::Double).ok_or_else(unsupported)?;
        format!("({variance} * ARRAY_SIZE({values}))")
    };
    Ok((sql, DuckdbType::Double))
}

fn compensated(name: &str, values: &str) -> String {
    let finish = if matches!(name, "FAVG") {
        "TRY_DIVIDE(s.total, s.n)"
    } else {
        "IF(s.n = 0, NULL, s.total)"
    };
    format!(
        "AGGREGATE({values}, NAMED_STRUCT('n', 0, 'total', 0D, 'c', 0D), (s, x) -> NAMED_STRUCT('n', s.n + 1, 'total', s.total + (x - s.c), 'c', ((s.total + (x - s.c)) - s.total) - (x - s.c)), s -> {finish})"
    )
}

fn unique_integers(input: &Input, key: &str, item: &str, nulls_last: bool) -> bool {
    let Some((_, values)) = input.numeric_values.iter().find(|(k, _)| k == key) else {
        return false;
    };
    let mut seen: std::collections::BTreeSet<i64> = std::collections::BTreeSet::new();
    let mut nulls = 0;
    for value in values {
        match value {
            None => nulls += 1,
            Some(x) if x.trunc() == *x && seen.insert(*x as i64) => {}
            _ => return false,
        }
    }
    !nulls_last
        || nulls <= 1
        || matches!(input.numeric_values.iter().find(|(k, _)| k == item), Some((_, items)) if items.iter().all(Option::is_none))
}

fn extreme(
    name: &str,
    (item, ty): (&str, DuckdbType),
    rest: &[Value],
    input: &Input,
) -> Result<ResultColumn, Refusal> {
    let [arg, extra @ ..] = rest else {
        return Err(unsupported());
    };
    let (key, order) = column(&arg["column"], &input.columns)?;
    if !matches!(ty, DuckdbType::Signed { .. } | DuckdbType::Varchar)
        || !order.is_numeric()
        || !finite(input, &key)
    {
        return Err(unsupported());
    }
    let index = sequence(input)?;
    let nulls_last = name.ends_with("_NULLS_LAST");
    let predicate = if nulls_last {
        "TRUE".to_owned()
    } else if name.ends_with("_NULL") {
        format!("`{key}` IS NOT NULL")
    } else {
        format!("`{key}` IS NOT NULL AND `{item}` IS NOT NULL")
    };
    let max = name.starts_with("ARG_MAX");
    let priority = if max {
        format!("`{key}` IS NOT NULL")
    } else {
        format!("`{key}` IS NULL")
    };
    let direction = if max { "MAX_BY" } else { "MIN_BY" };
    let tie = if max {
        format!("-CAST(`{index}` AS DECIMAL(20,0))")
    } else {
        format!("`{index}`")
    };
    match extra {
        [] => Ok((
            format!(
                "{direction}(`{item}`, STRUCT({priority}, `{key}`, {tie})) FILTER (WHERE {predicate})"
            ),
            ty,
        )),
        [limit]
            if matches!(limit["literal"]["literal_type"].as_str(), Some("number"))
                && matches!(order, DuckdbType::Signed { .. })
                && unique_integers(input, &key, item, nulls_last) =>
        {
            let n = limit["literal"]["value"]
                .as_str()
                .unwrap_or_default()
                .parse::<u8>()
                .map_err(|_| unsupported())?;
            if n == 0 {
                return Err(unsupported());
            }
            let rows = format!(
                "COLLECT_LIST(NAMED_STRUCT('p', {priority}, 'k', `{key}`, 'v', `{item}`)) FILTER (WHERE {predicate})"
            );
            let ascending = !max;
            Ok((
                format!(
                    "IF(COUNT_IF({predicate}) = 0, NULL, TRANSFORM(SLICE(SORT_ARRAY({rows}, {ascending}), 1, {n}), r -> r.v))"
                ),
                DuckdbType::list_of(ty),
            ))
        }
        _ => Err(unsupported()),
    }
}
