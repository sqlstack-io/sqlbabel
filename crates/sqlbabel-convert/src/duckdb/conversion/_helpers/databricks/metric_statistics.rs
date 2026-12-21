//! Restore literal row order before reducing floating-point observations on workers.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::name;
use crate::duckdb::conversion::_helpers::databricks::moments::matches_formula;
use crate::duckdb::conversion::_helpers::databricks::reductions::statistic;
use crate::duckdb::conversion::constants::DOUBLE_ZERO;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

const CENTS: DuckdbType = DuckdbType::Decimal {
    precision: 12,
    scale: 2,
};
const MAX_ROWS: usize = 999;
const MAX_FACTOR: i32 = 64;
const MAX_FACTORS: i32 = 8;

fn measured(query: &str) -> String {
    format!(
        "(SELECT round(x, CASE WHEN x = 0 THEN 9 ELSE greatest(9, 9 - CAST(floor(log10(abs(x))) AS INTEGER)) END) FROM ({query}) AS measured(x))"
    )
}

/// Spark requires a constant ROUND scale. Scale the DOUBLE first, as DuckDB does.
fn rounded(query: &str) -> (String, DuckdbType) {
    (
        format!(
            "(SELECT ROUND(x * factor, 0) / factor FROM (SELECT x, CASE WHEN x = 0 THEN 1E9 ELSE POWER(10D, GREATEST(9, 9 - FLOOR(LOG10(ABS(x))))) END AS factor FROM ({query}) AS measured(x)) AS scaled)"
        ),
        DuckdbType::Double,
    )
}

fn ordered(value: &str) -> String {
    format!(
        "ARRAY_COMPACT(TRANSFORM(ARRAY_SORT(COLLECT_LIST(NAMED_STRUCT('i', i, 'v', {value}))), r -> r.v))"
    )
}

pub(super) fn statistical_metric(
    node: &Value,
    relation: &str,
    alias: &str,
    input: &DatabricksInput,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let inner = "/from/expressions/0/subquery/this/select";
    let Some(mut projection) = node["subquery"]["this"]["select"]
        .pointer(inner)
        .and_then(|q| q.pointer(inner))
    else {
        return Ok(None);
    };
    while let Some(next) = projection.pointer(inner) {
        projection = next;
    }
    let Some((
        order,
        DuckdbType::Decimal {
            scale: 0,
            precision: 1..=3,
        },
    )) = input.columns.first()
    else {
        return Ok(None);
    };
    let Some((_, keys)) = input.cast_values.iter().find(|(key, _)| key == order) else {
        return Ok(None);
    };
    if keys.len() > MAX_ROWS
        || !keys
            .iter()
            .all(|v| v.is_some_and(|x| x.fract() == DOUBLE_ZERO))
        || !keys.windows(2).all(|w| w[0] < w[1])
    {
        return Ok(None);
    }
    let column = |index: usize| name(&projection["expressions"][index]["alias"]["alias"]);
    let ty = |name: &str| {
        input
            .columns
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, ty)| *ty)
    };
    let key = column(0)?;
    let select = |key: &str| format!(r#""{relation}"."{key}" AS "{key}""#);
    if projection["expressions"][1].is_object() {
        let second = column(1)?;
        if ty(&key) != Some(CENTS) || ty(&second) != Some(CENTS) {
            return Ok(None);
        }
        let source = format!(
            r#"(SELECT {}, {} FROM "{relation}") AS pairs(prediction, actual) WHERE prediction IS NOT NULL AND actual IS NOT NULL"#,
            select(&key),
            select(&second)
        );
        let target = format!(
            "(SELECT `{order}` AS i, `{key}` AS prediction, `{second}` AS actual FROM `{alias}`) AS pairs WHERE prediction IS NOT NULL AND actual IS NOT NULL"
        );
        return prediction(node, &source, &target);
    }
    let source = format!(
        r#"(SELECT {} FROM "{relation}") AS metric_input(v)"#,
        select(&key)
    );
    let target = format!("(SELECT `{order}` AS i, `{key}` AS v FROM `{alias}`) AS metric_input");
    match ty(&key) {
        Some(DuckdbType::Varchar) => {
            if matches_formula(
                node,
                &measured(&format!("SELECT round(avg(length(v)), 6) FROM {source}")),
            )? {
                return Ok(Some(rounded(&format!(
                    "SELECT ROUND(AVG(LENGTH(v)) * 1E6, 0) / 1E6 FROM {target}"
                ))));
            }
            if matches_formula(
                node,
                &measured(&format!(
                    "SELECT sqrt(round(var_samp(length(v)), 6)) FROM {source}"
                )),
            )? {
                let Some(var) = statistic(
                    "list_var_samp",
                    &ordered("CAST(LENGTH(v) AS DOUBLE)"),
                    DuckdbType::Double,
                ) else {
                    return Ok(None);
                };
                return Ok(Some(rounded(&format!(
                    "SELECT SQRT(ROUND(({var}) * 1E6, 0) / 1E6) FROM {target}"
                ))));
            }
            Ok(None)
        }
        Some(CENTS)
            if matches_formula(
                node,
                &measured(&format!(
                    "SELECT exp(avg(ln(CASE WHEN v > 0 THEN v END))) FROM {source}"
                )),
            )? =>
        {
            let Some((_, values)) = input.cast_values.iter().find(|(k, _)| k == &key) else {
                return Ok(None);
            };
            if !integral_geometric_mean(values) {
                return Ok(None);
            }
            Ok(Some(rounded(&format!(
                "SELECT EXP(AVG(LN(CASE WHEN v > 0 THEN CAST(v AS DOUBLE) END))) FROM {target}"
            ))))
        }
        Some(CENTS) => numeric(node, &source, &target),
        _ => Ok(None),
    }
}

/// Keep the product exact in 48 bits and the mean away from half-grid rounding boundaries.
fn integral_geometric_mean(values: &[Option<f64>]) -> bool {
    let mut product = 1.0;
    let mut count = 0;
    for &value in values.iter().flatten().filter(|v| **v > DOUBLE_ZERO) {
        if value > f64::from(MAX_FACTOR) || value.fract() != DOUBLE_ZERO || count == MAX_FACTORS {
            return false;
        }
        product *= value;
        count += 1;
    }
    count == 0 || (1..=MAX_FACTOR).any(|n| f64::from(n).powi(count) == product)
}

fn prediction(
    node: &Value,
    source: &str,
    target: &str,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    for (expression, sql) in [
        (
            "100 * avg(CASE WHEN prediction = actual THEN 1 ELSE 0 END)",
            "100 * AVG(CASE WHEN prediction = actual THEN 1 ELSE 0 END)",
        ),
        (
            "avg(actual - prediction)",
            "CAST(SUM((actual - prediction) * 100) AS DOUBLE) / (100 * NULLIF(COUNT(*), 0))",
        ),
        (
            "avg(abs(actual - prediction))",
            "CAST(SUM(ABS(actual - prediction) * 100) AS DOUBLE) / (100 * NULLIF(COUNT(*), 0))",
        ),
    ] {
        if matches_formula(
            node,
            &measured(&format!("SELECT {expression} FROM {source}")),
        )? {
            return Ok(Some(rounded(&format!("SELECT {sql} FROM {target}"))));
        }
    }
    let observations = format!(
        "SELECT CAST(prediction AS DOUBLE) AS p, CAST(actual AS DOUBLE) AS a, avg(actual) OVER () AS m FROM {source}"
    );
    let score = format!(
        "SELECT CASE WHEN min(a) <> max(a) THEN 1 - sum(power(a - p, 2)) / nullif(sum(power(a - m, 2)), 0) END FROM ({observations}) AS observations"
    );
    if matches_formula(node, &measured(&score))? {
        let values = format!(
            "SELECT i, CAST(prediction AS DOUBLE) AS p, CAST(actual AS DOUBLE) AS a, CAST(SUM(actual * 100) OVER () AS DOUBLE) / (100 * COUNT(*) OVER ()) AS m FROM {target}"
        );
        let squares = |term: &str| {
            statistic(
                "list_sum",
                &ordered(&format!("POWER(a - {term}, 2)")),
                DuckdbType::Double,
            )
        };
        let (Some(error), Some(total)) = (squares("p"), squares("m")) else {
            return Ok(None);
        };
        return Ok(Some(rounded(&format!(
            "SELECT CASE WHEN MIN(a) <> MAX(a) THEN 1 - ({error}) / NULLIF(({total}), 0) END FROM ({values}) AS observations"
        ))));
    }
    for (expression, value, root) in [
        (
            "100 * avg(abs((actual - prediction) / nullif(actual, 0)))",
            "ABS(CAST(actual - prediction AS DOUBLE) / NULLIF(CAST(actual AS DOUBLE), 0))",
            false,
        ),
        (
            "sqrt(avg(power(actual - prediction, 2)))",
            "POWER(CAST(actual - prediction AS DOUBLE), 2)",
            true,
        ),
    ] {
        if matches_formula(
            node,
            &measured(&format!("SELECT {expression} FROM {source}")),
        )? {
            let Some(avg) = statistic("list_avg", &ordered(value), DuckdbType::Double) else {
                return Ok(None);
            };
            let sql = if root {
                format!("SQRT({avg})")
            } else {
                format!("100 * {avg}")
            };
            return Ok(Some(rounded(&format!("SELECT {sql} FROM {target}"))));
        }
    }
    Ok(None)
}

/// Divide DECIMAL(20,2) by DECIMAL(5,0) to round the mean directly to eight places.
fn numeric(
    node: &Value,
    source: &str,
    target: &str,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let mean = format!(
        "(SELECT CASE WHEN n > 0 THEN CAST(CAST(((CAST(CAST(s AS DECIMAL(38,2)) * 100000000 AS HUGEINT) * 10) // CAST(n AS HUGEINT)) AS DECIMAL(38,0)) * 0.000000001 AS DECIMAL(30,8)) END FROM (SELECT CAST(sum(v) AS DECIMAL(24,2)) AS s, count(v) AS n FROM {source}) AS totals)"
    );
    if matches_formula(node, &mean)? {
        return Ok(Some((
            format!(
                "(SELECT CAST(CAST(SUM(v) AS DECIMAL(20,2)) / CAST(NULLIF(COUNT(v), 0) AS DECIMAL(5,0)) AS DECIMAL(30,8)) FROM {target})"
            ),
            DuckdbType::Decimal {
                precision: 30,
                scale: 8,
            },
        )));
    }
    if matches_formula(
        node,
        &measured(&format!("SELECT median(CAST(v AS DOUBLE)) FROM {source}")),
    )? {
        return Ok(Some(rounded(&format!(
            "SELECT PERCENTILE(CAST(v AS DOUBLE), 0.5) FROM {target}"
        ))));
    }
    if matches_formula(
        node,
        &measured(&format!(
            "SELECT count(*) / nullif(sum(CAST(round(1 / v, 6) AS DECIMAL(18,6))), 0) FROM {source} WHERE v <> 0"
        )),
    )? {
        return Ok(Some(rounded(&format!(
            "SELECT COUNT(*) / NULLIF(CAST(SUM(CAST(ROUND((1D / CAST(v AS DOUBLE)) * 1E6, 0) / 1E6 AS DECIMAL(18,6))) AS DOUBLE), 0) FROM {target} WHERE v <> 0"
        ))));
    }
    let centered = format!(
        "(SELECT i, CAST((v - MIN(v) OVER ()) * 100 AS DOUBLE) AS cents FROM {target}) AS centered"
    );
    for expr in [
        "round(var_samp(cents) / 10000, 10)",
        "sqrt(round(var_samp(cents) / 10000, 10))",
    ] {
        let query = format!(
            "SELECT {expr} FROM (SELECT (v - min(v) OVER ()) * 100 AS cents FROM {source}) AS centered"
        );
        if matches_formula(node, &measured(&query))? {
            let Some(var) = statistic("list_var_samp", &ordered("cents"), DuckdbType::Double)
            else {
                return Ok(None);
            };
            let sql = format!("ROUND(({var}) / 10000 * 1E10, 0) / 1E10");
            let value = if expr.starts_with("sqrt") {
                format!("SQRT({sql})")
            } else {
                sql
            };
            return Ok(Some(rounded(&format!("SELECT {value} FROM {centered}"))));
        }
    }
    z_score(node, source, &centered)
}

fn z_score(
    node: &Value,
    source: &str,
    centered: &str,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let sample = format!(
        "(SELECT v, count(v) OVER () AS n, avg(v) OVER () AS center, stddev_samp(v) OVER () AS spread FROM (SELECT CAST((v - min(v) OVER ()) * 100 AS DOUBLE) AS v FROM {source}) AS observations) AS measured_rows"
    );
    for limit in ["3", "4.5"] {
        let hits = format!(
            "count(CASE WHEN n >= 100 AND (spread > 0 AND abs(v - center) > {limit} * spread) THEN 1 END)"
        );
        let count = matches_formula(
            node,
            &format!("(SELECT CAST({hits} AS DECIMAL(13,0)) FROM {sample})"),
        )?;
        if !count
            && !matches_formula(
                node,
                &measured(&format!(
                    "SELECT 100 * {hits} / nullif(count(*), 0) FROM {sample}"
                )),
            )?
        {
            continue;
        }
        let Some(spread) = statistic("list_stddev_samp", "observations", DuckdbType::Double) else {
            return Ok(None);
        };
        let summary = format!(
            "(SELECT observations, center, total, {spread} AS spread FROM (SELECT {} AS observations, AVG(cents) AS center, COUNT(*) AS total FROM {centered}) AS sample_values) AS stats",
            ordered("cents")
        );
        let hits = format!(
            "CASE WHEN ARRAY_SIZE(observations) >= 100 AND spread > 0 THEN ARRAY_SIZE(FILTER(observations, v -> ABS(v - center) > {limit} * spread)) ELSE 0 END"
        );
        if count {
            return Ok(Some((
                format!("(SELECT CAST({hits} AS DECIMAL(13,0)) FROM {summary})"),
                DuckdbType::Decimal {
                    precision: 13,
                    scale: 0,
                },
            )));
        }
        return Ok(Some(rounded(&format!(
            "SELECT 100 * ({hits}) / total FROM {summary}"
        ))));
    }
    Ok(None)
}
