//! Reconstruct the order of literal rows before reducing a distributed collection.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::SIGNED_INTEGER_RESULT;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, name, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::json::group_structure;
use crate::duckdb::conversion::_helpers::databricks::query::fixture_rows;
use crate::duckdb::conversion::_helpers::databricks::reductions::{
    bivariate, exact_intercept, moments, statistic,
};
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::expressions::casts::{decimal_text_value, target_type};
use crate::duckdb::conversion::_helpers::expressions::lists::integer_bins;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, list, outside, outside_function, understood,
};
use crate::duckdb::conversion::constants::AGGREGATE_RULE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType, Element};

type ResultColumn = (String, DuckdbType);

const ZERO: f64 = 0.0;
const RESERVOIR_SIZE: usize = 8192;
/// AVG carries four extra decimal places. Below this count a non-tie is more than half a guard unit from a tie.
const DECIMAL_AVG_LIMIT: usize = 10_000;
/// Leave room for fourth powers and their partial sums in a DOUBLE accumulator.
const MOMENT_BOUND: f64 = 1e60;

/// Count each right-closed bin separately so empty bins survive and NULLs never count.
pub(super) fn histogram(
    select: &Value,
    log: &ProvenanceLog,
) -> Result<Option<(String, Columns)>, Refusal> {
    let Ok((op, [table, arg])) = scalar(&select["from"]["expressions"][0]["function"]) else {
        return Ok(None);
    };
    if !matches!(op.as_str(), "histogram_values") {
        return Ok(None);
    }
    let invalid = || {
        outside_function(
            &op,
            "expected a closed BIGINT column and default bins".to_owned(),
        )
    };
    let fields = understood(
        select,
        "select",
        &["with", "expressions", "from", "order_by"],
    )?;
    let from = understood(&select["from"], "from", &["expressions"])?;
    let order = understood(&select["order_by"], "order_by", &["all"])?;
    understood(field(order, "all"), "order_by", &[])?;
    let [item] = list(fields, "expressions") else {
        return Err(invalid());
    };
    understood(&item["star"], "star", &[])?;
    understood(&table["column"], "column", &["name"])?;
    let with = &select["with"];
    let ctes = understood(with, "with", &["ctes"])?;
    let [cte] = list(ctes, "ctes") else {
        return Err(invalid());
    };
    let (alias, body, input) = fixture_rows(with, log)?;
    let (key, ty) = bound_column(&arg["column"], &input)?;
    if list(from, "expressions").len() != 1
        || !name(&table["column"]["name"])?.eq_ignore_ascii_case(&alias)
        || ty != DuckdbType::BIGINT
    {
        return Err(invalid());
    }
    let index = input
        .columns
        .iter()
        .position(|(k, _)| *k == key)
        .ok_or_else(invalid)?;
    let mut rows = vec![&cte["this"]];
    let mut values: Vec<i128> = Vec::new();
    while let Some(row) = rows.pop() {
        if let Some(union) = row.get("union") {
            rows.extend([&union["left"], &union["right"]]);
            continue;
        }
        let cell = &row["select"]["expressions"][index]["alias"]["this"]["cast"]["this"];
        if cell.get("null").is_none() {
            values.push(i128::from(integer(cell).ok_or_else(invalid)?));
        }
    }
    let low = *values.iter().min().ok_or_else(invalid)?;
    let high = *values.iter().max().ok_or_else(invalid)?;
    if low == high || values.len() > u32::MAX as usize {
        return Err(invalid());
    }
    let _rule = log.rule(AGGREGATE_RULE);
    let mut parts: Vec<String> = Vec::new();
    let mut above = String::new();
    for bound in integer_bins((low, high), 10, true) {
        parts.push(format!("SELECT {bound}L AS `bin`, COUNT(*) AS `count` FROM `{alias}` WHERE {above}`{key}` <= {bound}L"));
        above = format!("`{key}` > {bound}L AND ");
    }
    log.divergence(SIGNED_INTEGER_RESULT, "fn:histogram_values");
    Ok(Some((
        format!(
            "WITH `{alias}` AS ({body}) {} ORDER BY `bin` ASC NULLS LAST",
            parts.join(" UNION ALL ")
        ),
        vec![
            ("bin".to_owned(), DuckdbType::BIGINT),
            ("count".to_owned(), DuckdbType::BIGINT),
        ],
    )))
}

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

pub(super) fn filtered_sum(
    call: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<ResultColumn, Refusal> {
    let fields = understood(
        call,
        "aggregate_function",
        &["name", "args", "set_quantifier", "filter"],
    )?;
    let [arg] = list(fields, "args") else {
        return Err(unsupported());
    };
    let (item, ty) = bound_column(&arg["column"], input)?;
    if !matches!(field(fields, "set_quantifier").as_str(), Some("none")) {
        return Err(unsupported());
    }
    let (condition, DuckdbType::Boolean) = expression(field(fields, "filter"), input, log)? else {
        return Err(unsupported());
    };
    let sql = format!("IF({condition}, `{item}`, NULL)");
    match ty {
        DuckdbType::Signed { .. } if exact_integer_sum(input, &item) => Ok((
            format!("CAST(SUM({sql}) AS DECIMAL(38,0))"),
            DuckdbType::Hugeint,
        )),
        DuckdbType::Double if finite(input, &item) => {
            let rows = gathered(sequence(input)?, &sql);
            let sum = statistic("list_sum", &format!("ARRAY_COMPACT({rows})"), ty)
                .ok_or_else(unsupported)?;
            Ok((sum, ty))
        }
        _ => Err(unsupported()),
    }
}

pub(super) fn ordered_list(call: &Value, input: &Input) -> Result<ResultColumn, Refusal> {
    let fields = understood(
        call,
        "aggregate_function",
        &["name", "args", "set_quantifier", "order_by"],
    )?;
    let ([arg, rest @ ..], [term]) = (list(fields, "args"), list(fields, "order_by")) else {
        return Err(unsupported());
    };
    let op = field(fields, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let term = understood(term, "order_by", &["this", "explicit_asc"])?;
    let (key, order) = bound_column(&field(term, "this")["column"], input)?;
    let (item, ty) = bound_column(&arg["column"], input)?;
    if !matches!(field(fields, "set_quantifier").as_str(), Some("none"))
        || !matches!(ty, DuckdbType::Signed { .. } | DuckdbType::Varchar)
        || !matches!(order, DuckdbType::Signed { .. } | DuckdbType::Varchar)
        || (key != item && !input.distinct.contains(&key))
    {
        return Err(unsupported());
    }
    let rows = gathered(&key, &format!("`{item}`"));
    if matches!(op.as_str(), "string_agg" | "listagg") && ty == DuckdbType::Varchar {
        let separator = match rest {
            [] => "','".to_owned(),
            [v] if matches!(v["literal"]["literal_type"].as_str(), Some("string")) => {
                string_literal(v["literal"]["value"].as_str().ok_or_else(unsupported)?)
            }
            _ => return Err(unsupported()),
        };
        return Ok((
            format!("IF(COUNT(`{item}`) = 0, NULL, ARRAY_JOIN({rows}, {separator}))"),
            ty,
        ));
    }
    if !matches!(op.as_str(), "list" | "array_agg") || !rest.is_empty() {
        return Err(unsupported());
    }
    Ok((
        format!("IF(COUNT(*) = 0, NULL, {rows})"),
        DuckdbType::list_of(ty),
    ))
}

fn numbers<'a>(input: &'a Input, key: &str) -> Result<&'a [Option<f64>], Refusal> {
    input
        .numeric_values
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_slice())
        .ok_or_else(unsupported)
}

fn finite(input: &Input, key: &str) -> bool {
    matches!(numbers(input,key),Ok(values) if values.iter().flatten().all(|x| x.is_finite()))
}

pub(super) fn within_group(call: &Value, input: &Input) -> Result<ResultColumn, Refusal> {
    let fields = understood(call, "within_group", &["this", "order_by"])?;
    let [term] = list(fields, "order_by") else {
        return Err(unsupported());
    };
    let term = understood(term, "order_by", &["this", "explicit_asc", "desc"])?;
    let (item, ty) = bound_column(&field(term, "this")["column"], input)?;
    let (op, args) = scalar(&field(fields, "this")["function"])?;
    let desc = field(term, "desc").as_bool().unwrap_or_default();
    match (op.as_str(), args, desc) {
        ("mode", [], false) if matches!(ty, DuckdbType::Signed { .. }) => {
            Ok((format!("MODE(`{item}`, TRUE)"), ty))
        }
        ("percentile_cont", [q], false) => quantile("QUANTILE_CONT", (&item, ty), q, input),
        ("percentile_disc", [q], true) => quantile("DESC_DISC", (&item, ty), q, input),
        _ => Err(unsupported()),
    }
}

/// Cancel factors of five and leave enough bits for every INT array length.
fn exact_rank(raw: &str) -> bool {
    let fraction = raw
        .split_once('.')
        .map_or("", |(_, digits)| digits.trim_end_matches('0'));
    let Ok(scale) = u8::try_from(fraction.len()) else {
        return false;
    };
    u32::from(scale) + i32::BITS <= f64::MANTISSA_DIGITS
        && matches!(decimal_text_value(raw, scale), Some(n) if n % 5_i128.pow(u32::from(scale)) == 0)
}

/// A reservoir containing every row never samples or replaces a value.
fn quantile(
    name: &str,
    (item, ty): (&str, DuckdbType),
    fraction: &Value,
    input: &Input,
) -> Result<ResultColumn, Refusal> {
    let decimal = matches!(name, "QUANTILE_DISC")
        && matches!(ty, DuckdbType::Decimal { .. })
        && fraction.get("literal").is_some();
    if !decimal
        && (!matches!(ty, DuckdbType::Signed { .. } | DuckdbType::Double) || !finite(input, item))
    {
        return Err(unsupported());
    }
    if matches!(name, "RESERVOIR_QUANTILE") && numbers(input, item)?.len() > RESERVOIR_SIZE {
        return Err(unsupported());
    }
    render_quantile(name, (item, ty), fraction, "")
}

/// A discrete rank selects an existing decimal without interpolation or widening.
pub(super) fn render_quantile(
    name: &str,
    (item, ty): (&str, DuckdbType),
    fraction: &Value,
    window: &str,
) -> Result<ResultColumn, Refusal> {
    let continuous = matches!(name, "QUANTILE_CONT");
    let result = if continuous { DuckdbType::Double } else { ty };
    let sorted = format!(
        "SORT_ARRAY(COLLECT_LIST(`{item}`){window}, {})",
        !matches!(name, "DESC_DISC")
    );
    let rank = |node: &Value| -> Result<String, Refusal> {
        let literal = understood(&node["literal"], "literal", &["literal_type", "value"])?;
        let raw = field(literal, "value").as_str().ok_or_else(unsupported)?;
        if !matches!(field(literal, "literal_type").as_str(), Some("number"))
            || !matches!(raw.parse::<f64>(),Ok(q) if (ZERO..=1.0).contains(&q))
            || (!matches!(name, "RESERVOIR_QUANTILE" | "QUANTILE_CONT") && !exact_rank(raw))
        {
            return Err(unsupported());
        }
        let q = format!("CAST('{raw}' AS DOUBLE)");
        let pos = format!("((ARRAY_SIZE(v) - 1) * {q})");
        Ok(match name {
            "RESERVOIR_QUANTILE" => format!("GET(v, FLOOR({pos}))"),
            "QUANTILE_CONT" => format!(
                "(GET(v, FLOOR({pos})) * (1D - ({pos} % 1D)) + GET(v, CEIL({pos})) * ({pos} % 1D))"
            ),
            _ => format!("GET(v, GREATEST(0, CEIL(ARRAY_SIZE(v) * {q}) - 1))"),
        })
    };
    let (sql, output) = if let Some(array) = fraction.get("array") {
        let fields = understood(array, "array", &["expressions"])?;
        let args = list(fields, "expressions");
        if args.is_empty() || matches!(name, "DESC_DISC") {
            return Err(unsupported());
        }
        let ranks = args.iter().map(rank).collect::<Result<Vec<_>, _>>()?;
        (
            format!("ARRAY({})", ranks.join(", ")),
            DuckdbType::list_of(result),
        )
    } else {
        (rank(fraction)?, result)
    };
    Ok((
        format!("GET(TRANSFORM(ARRAY({sorted}), v -> IF(ARRAY_SIZE(v) = 0, NULL, {sql})), 0)"),
        output,
    ))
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

/// Even decimal medians average unscaled integers as doubles, then truncate before restoring the scale.
pub(super) fn group_median(
    arg: &Value,
    distinct: bool,
    input: &Input,
) -> Result<ResultColumn, Refusal> {
    use DuckdbType::{Decimal, Double, Signed};
    let (value, ty) = if let Some(cast) = arg.get("cast") {
        let fields = understood(cast, "cast", &["this", "to"])?;
        let (key, Decimal { scale, .. }) = bound_column(&fields["this"]["column"], input)? else {
            return Err(unsupported());
        };
        let target = target_type(&fields["to"])?;
        if !matches!(target, Decimal {scale: s, ..} if s == scale) {
            return Err(unsupported());
        }
        (format!("CAST(`{key}` AS {})", target.name()), target)
    } else {
        let (key, ty) = bound_column(&arg["column"], input)?;
        if matches!(ty, Signed { .. } | Double) && !finite(input, &key) {
            return Err(unsupported());
        }
        (format!("`{key}`"), ty)
    };
    let collect = if distinct {
        "COLLECT_SET"
    } else {
        "COLLECT_LIST"
    };
    let values = format!("{collect}({value})");
    match ty {
        Signed { .. } | Double => Ok((
            statistic(
                "list_median",
                &format!("TRANSFORM({values}, x -> CAST(x AS DOUBLE))"),
                Double,
            )
            .ok_or_else(unsupported)?,
            Double,
        )),
        Decimal {
            precision: 1..=18,
            scale,
        } => {
            let factor = 10_u64.pow(u32::from(scale));
            let mid = "ARRAY_SIZE(v) DIV 2";
            let mean = format!(
                "(CAST(GET(v, {mid} - 1) * {factor} AS DOUBLE) / 2D + CAST(GET(v, {mid}) * {factor} AS DOUBLE) / 2D)"
            );
            let even = format!("CAST(CAST({mean} AS BIGINT) AS DECIMAL(19,0)) * 1E-{scale}BD");
            Ok((
                format!(
                    "GET(TRANSFORM(ARRAY(ARRAY_SORT({values})), v -> IF(ARRAY_SIZE(v) % 2 = 1, GET(v, {mid}), CAST({even} AS {}))), 0)",
                    ty.name()
                ),
                ty,
            ))
        }
        _ => Err(unsupported()),
    }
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
            | "COUNT_IF"
            | "COUNTIF"
            | "GROUPING"
            | "QUANTILE"
            | "QUANTILE_CONT"
            | "QUANTILE_DISC"
            | "RESERVOIR_QUANTILE"
            | "ENTROPY"
            | "SUM"
            | "DECIMAL_AVERAGE"
            | "GEOMEAN"
            | "GEOMETRIC_MEAN"
            | "SKEWNESS"
            | "KURTOSIS"
            | "KURTOSIS_POP"
            | "CORR"
            | "COVAR_POP"
            | "COVAR_SAMP"
            | "REGR_SXY"
            | "REGR_INTERCEPT"
            | "LTTB"
            | "REGR_SLOPE"
            | "REGR_R2"
            | "WEIGHTED_AVG"
            | "WAVG"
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
            | "MEDIAN"
            | "MODE"
            | "JSON_GROUP_ARRAY"
            | "JSON_GROUP_OBJECT"
            | "JSON_GROUP_STRUCTURE"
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
    if matches!(name, "MEDIAN") && rest.is_empty() {
        return group_median(arg, false, input).map(Some);
    }
    if matches!(name, "LTTB") {
        return triangle(args, input).map(Some);
    }
    if matches!(name, "COUNT_IF" | "COUNTIF") && rest.is_empty() {
        let (predicate, DuckdbType::Boolean) = expression(arg, input, log)? else {
            return Err(unsupported());
        };
        return Ok(Some((
            format!("SUM(CAST(CAST({predicate} AS INT) AS DECIMAL(38,0)))"),
            DuckdbType::Hugeint,
        )));
    }
    if matches!(name, "MIN" | "MAX") && arg.get("column").is_none() {
        return Ok(None);
    }
    let (item, ty) = bound_column(&arg["column"], input)?;
    if matches!(name, "MIN" | "MAX") && ty != Double {
        return Ok(None);
    }
    if matches!(name, "JSON_GROUP_OBJECT") {
        let [value] = rest else {
            return Err(unsupported());
        };
        let (value, Signed { .. }) = bound_column(&value["column"], input)? else {
            return Err(unsupported());
        };
        let (_, keys) = input
            .text_values
            .iter()
            .find(|(key, _)| *key == item)
            .ok_or_else(unsupported)?;
        if ty != DuckdbType::Varchar
            || (!input.singleton_groups && keys.len() > 1)
            || keys.iter().any(|key| key.chars().any(char::is_control))
        {
            return Err(unsupported());
        }
        return Ok(Some((
            format!(
                "IF(COUNT(*) = 0, NULL, TO_JSON(MAP_FROM_ENTRIES(COLLECT_LIST(NAMED_STRUCT('key', `{item}`, 'value', `{value}`)))))"
            ),
            DuckdbType::Json,
        )));
    }
    if name.starts_with("ARG_") {
        return extreme(name, (&item, ty), rest, input).map(Some);
    }
    if matches!(
        name,
        "QUANTILE" | "QUANTILE_CONT" | "QUANTILE_DISC" | "RESERVOIR_QUANTILE"
    ) {
        let [fraction] = rest else {
            return Err(unsupported());
        };
        return quantile(name, (&item, ty), fraction, input).map(Some);
    }
    if name.starts_with("REGR_")
        || matches!(
            name,
            "CORR" | "COVAR_POP" | "COVAR_SAMP" | "WEIGHTED_AVG" | "WAVG"
        )
    {
        return paired(name, (&item, ty), rest, input).map(Some);
    }
    if !rest.is_empty() {
        return Err(unsupported());
    }
    let value = format!("`{item}`");
    let result = match name {
        "MODE" if matches!(ty, Signed { .. }) && exact_integer_sum(input, &item) => {
            let mut present = numbers(input, &item)?.iter().flatten();
            if let Some(first) = present.next()
                && present.any(|n| n != first)
            {
                return Err(outside_function(
                    name,
                    "expected at most one distinct non-null mode candidate".to_owned(),
                ));
            }
            (format!("MODE({value}, TRUE)"), ty)
        }
        "MODE" => {
            return Err(outside_function(
                name,
                "expected exact integer mode candidates".to_owned(),
            ));
        }
        "GROUPING_ID" | "GROUPING" => (
            format!("CAST(GROUPING({value}) AS BIGINT)"),
            DuckdbType::BIGINT,
        ),
        "ENTROPY" if matches!(ty, Signed { .. } | DuckdbType::Varchar) => {
            let rows = gathered(sequence(input)?, &value);
            (
                format!(
                    "GET(TRANSFORM(ARRAY(ARRAY_COMPACT({rows})), v -> AGGREGATE(ARRAY_DISTINCT(v), 0D, (s, x) -> s + GET(TRANSFORM(ARRAY(ARRAY_SIZE(FILTER(v, z -> z = x)) / ARRAY_SIZE(v)), p -> -p * LOG2(p)), 0))), 0)"
                ),
                Double,
            )
        }
        "SUM" | "AVG" | "DECIMAL_AVERAGE"
            if matches!(
                ty,
                DuckdbType::Decimal {
                    precision: 1..=18,
                    ..
                }
            ) =>
        {
            let DuckdbType::Decimal { scale, .. } = ty else {
                return Err(unsupported());
            };
            if matches!(name, "SUM") {
                return Ok(Some((
                    format!("CAST(SUM({value}) AS DECIMAL(38,{scale}))"),
                    DuckdbType::Decimal {
                        precision: 38,
                        scale,
                    },
                )));
            }
            if matches!(name, "DECIMAL_AVERAGE") {
                if numbers(input, sequence(input)?)?.len() >= DECIMAL_AVG_LIMIT {
                    return Err(unsupported());
                }
                return Ok(Some((
                    format!("CAST(BROUND(AVG({value}), {scale}) AS {})", ty.name()),
                    ty,
                )));
            }
            if input.grouped {
                let factor = 10_u64.pow(u32::from(scale));
                return Ok(Some((
                    format!(
                        "TRY_DIVIDE(CAST(SUM({value} * {factor}) AS DOUBLE), COUNT({value}) * {factor}D)"
                    ),
                    Double,
                )));
            }
            (
                format!("TRY_DIVIDE(CAST(SUM({value}) AS DOUBLE), COUNT({value}))"),
                Double,
            )
        }
        "SUM" if matches!(ty, Signed { .. }) && exact_integer_sum(input, &item) => (
            format!("CAST(SUM({value}) AS DECIMAL(38,0))"),
            DuckdbType::Hugeint,
        ),
        "MIN" | "MAX" if finite(input, &item) => (format!("{name}({value})"), ty),
        "JSON_GROUP_STRUCTURE" if ty == DuckdbType::Json => (
            group_structure(input, &item).ok_or_else(unsupported)?,
            DuckdbType::Json,
        ),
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
                "SKEWNESS" | "KURTOSIS" | "KURTOSIS_POP"
                    if numbers(input, &item)?
                        .iter()
                        .flatten()
                        .all(|v| v.abs() <= MOMENT_BOUND) =>
                {
                    moments(name, &values)
                }
                "GEOMEAN" | "GEOMETRIC_MEAN"
                    if numbers(input, &item)?.iter().flatten().all(|x| *x > ZERO) =>
                {
                    format!(
                        "EXP(TRY_DIVIDE(AGGREGATE({values}, 0D, (s, x) -> s + LN(x)), ARRAY_SIZE({values})))"
                    )
                }
                "SUM" if ty != Double => return Err(unsupported()),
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

/// With three samples the endpoints are fixed and only one triangle must be chosen.
fn triangle(args: &[Value], input: &Input) -> Result<ResultColumn, Refusal> {
    let [x, y, n] = args else {
        return Err(unsupported());
    };
    if integer(n) != Some(3) || input.grouped || input.generated.is_some() || input.outer.is_some()
    {
        return Err(outside_function(
            "LTTB",
            "expected an ordered reduction to three points over ungrouped rows".to_owned(),
        ));
    }
    let axis = |arg: &Value| {
        let (key, DuckdbType::Double) = bound_column(&arg["column"], input)? else {
            return Err(unsupported());
        };
        for value in numbers(input, &key)?.iter().flatten() {
            const SCALE: f64 = 256.0;
            const MAX_COORDINATE: f64 = (1 << 24) as f64;
            let scaled = value * SCALE;
            if scaled.fract() != ZERO || scaled.abs() > MAX_COORDINATE {
                return Err(unsupported());
            }
        }
        Ok(key)
    };
    let (x, y) = (axis(x)?, axis(y)?);
    let point =
        format!("IF(`{x}` IS NULL OR `{y}` IS NULL, NULL, NAMED_STRUCT('x', `{x}`, 'y', `{y}`))");
    let rows = gathered(sequence(input)?, &point);
    let area = "ABS((v[0].x - ELEMENT_AT(v, -1).x) * (p.y - v[0].y) - (v[0].x - p.x) * (ELEMENT_AT(v, -1).y - v[0].y))";
    let winner = format!(
        "AGGREGATE(SLICE(v, 2, ARRAY_SIZE(v) - 2), NAMED_STRUCT('area', -1D, 'point', v[0]), (s, p) -> IF({area} > s.area, NAMED_STRUCT('area', {area}, 'point', p), s), s -> s.point)"
    );
    let sql = format!(
        "GET(TRANSFORM(ARRAY(ARRAY_COMPACT({rows})), v -> CASE WHEN ARRAY_SIZE(v) = 0 THEN NULL WHEN ARRAY_SIZE(v) <= 3 THEN v ELSE ARRAY(v[0], {winner}, ELEMENT_AT(v, -1)) END), 0)"
    );
    let element = Element::of(DuckdbType::Double).ok_or_else(unsupported)?;
    Ok((sql, DuckdbType::Pairs(element, element)))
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
    let (x, other) = bound_column(&arg["column"], input)?;
    if ty != other
        || !matches!(ty, DuckdbType::Signed { .. } | DuckdbType::Double)
        || !finite(input, y)
        || !finite(input, &x)
    {
        return Err(unsupported());
    }
    if matches!(name, "REGR_INTERCEPT") {
        let pairs: Vec<(f64, f64)> = numbers(input, &x)?
            .iter()
            .zip(numbers(input, y)?)
            .filter_map(|(a, b)| a.zip(*b))
            .collect();
        if pairs.is_empty() {
            return Ok((format!("REGR_INTERCEPT(`{y}`, `{x}`)"), DuckdbType::Double));
        }
        if input.generated.is_some()
            || input.outer.is_some()
            || sequence(input).is_err()
            || !exact_intercept(&pairs, input.grouped || input.filtered)
        {
            return Err(outside_function(
                name,
                "cannot guarantee intercept rounding for complete pairs".to_owned(),
            ));
        }
    }
    if !matches!(name, "REGR_AVGX" | "REGR_AVGY" | "REGR_SXX" | "REGR_SYY") {
        if numbers(input, y)?
            .iter()
            .chain(numbers(input, &x)?)
            .flatten()
            .any(|v| v.abs() > MOMENT_BOUND)
        {
            return Err(unsupported());
        }
        let pair = format!(
            "IF(`{x}` IS NULL OR `{y}` IS NULL, NULL, NAMED_STRUCT('x', CAST(`{x}` AS DOUBLE), 'y', CAST(`{y}` AS DOUBLE)))"
        );
        let rows = gathered(sequence(input)?, &pair);
        let values = format!("ARRAY_COMPACT({rows})");
        if matches!(name, "WEIGHTED_AVG" | "WAVG")
            && ty != DuckdbType::Double
            && !(ty == DuckdbType::BIGINT
                && exact_integer_sum(input, y)
                && exact_integer_sum(input, &x)
                && numbers(input, y)?
                    .iter()
                    .zip(numbers(input, &x)?)
                    .map(|(a, b)| (a.unwrap_or_default() * b.unwrap_or_default()).abs())
                    .sum::<f64>()
                    < (1_u64 << f64::MANTISSA_DIGITS) as f64)
        {
            return Err(unsupported());
        }
        return Ok((bivariate(name, &values), DuckdbType::Double));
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
    let (key, order) = bound_column(&arg["column"], input)?;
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
