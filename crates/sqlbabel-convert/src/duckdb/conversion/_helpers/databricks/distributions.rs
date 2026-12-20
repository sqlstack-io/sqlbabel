//! Distribution metrics over a closed projection of decimal values.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::moments::matches_formula;
use crate::duckdb::conversion::constants::PERCENT_POPULATION_LIMIT;
use crate::duckdb::conversion::models::DuckdbType;

fn population(node: &Value) -> usize {
    match node.get("union") {
        Some(union) => population(&union["left"]) + population(&union["right"]),
        None => 1,
    }
}

/// Centered cents and their interpolated quarters fit exactly in DOUBLE for DECIMAL(12,2).
pub(super) fn distribution(
    node: &Value,
    source: &str,
    input: &str,
    body: &Value,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let groups = |rows: &str, alias: &str| {
        format!(
            "(SELECT CAST(COUNT(*) AS DECIMAL(18,0)) FROM (SELECT v FROM {rows} GROUP BY v HAVING COUNT(*) > 1){alias})"
        )
    };
    if matches_formula(node, &groups(source, ""))? {
        return Ok(Some((
            groups(input, " AS repeated"),
            DuckdbType::Decimal {
                precision: 18,
                scale: 0,
            },
        )));
    }
    for test in ["n > 1", "n = 1"] {
        let frequency = |rows: &str| {
            format!("SELECT COUNT(*) OVER (PARTITION BY v) AS n FROM {rows} WHERE v IS NOT NULL")
        };
        let hits = format!("COUNT(CASE WHEN {test} THEN 1 END)");
        let expected = format!(
            "(SELECT CAST(COALESCE(CAST(((CAST({hits} AS HUGEINT) * 100000000000 + COUNT(*) // 2) // NULLIF(COUNT(*), 0)) AS DECIMAL(12,0)) * 0.000000001, 0) AS DOUBLE) FROM ({}))",
            frequency(source)
        );
        if matches_formula(node, &expected)? {
            let sql = format!(
                "(SELECT CAST(COALESCE(CAST((CAST({hits} AS DECIMAL(20,0)) * 100000000000 + (COUNT(*) DIV 2)) DIV NULLIF(COUNT(*), 0) AS DECIMAL(12,0)) * 0.000000001, 0) AS DOUBLE) FROM ({}) AS frequencies)",
                frequency(input)
            );
            return Ok(Some((sql, DuckdbType::Double)));
        }
    }

    let observations =
        |rows: &str| format!("SELECT CAST((v - min(v) OVER ()) * 100 AS DOUBLE) AS v FROM {rows}");
    let quartiles = format!(
        "SELECT v, count(v) OVER () AS n, quantile_cont(v, 0.25) OVER () AS q1, median(v) OVER () AS q2, quantile_cont(v, 0.75) OVER () AS q3 FROM ({}) AS observations",
        observations(source)
    );
    let target = format!(
        "SELECT v, COUNT(v) OVER () AS n, PERCENTILE(v, 0.25) OVER () AS q1, PERCENTILE(v, 0.5) OVER () AS q2, PERCENTILE(v, 0.75) OVER () AS q3 FROM ({}) AS observations",
        observations(input)
    );
    for bounds in [
        "q1 - 3 * (q2 - q1) AND q3 + 3 * (q3 - q2)",
        "q1 - 6 * (q2 - q1) AND q3 + 6 * (q3 - q2)",
        "q1 - 1.5 * (q3 - q1) AND q3 + 1.5 * (q3 - q1)",
        "q1 - 3 * (q3 - q1) AND q3 + 3 * (q3 - q1)",
    ] {
        let count = format!("count(CASE WHEN n >= 100 AND (v NOT BETWEEN {bounds}) THEN 1 END)");
        let total = |rows: &str| {
            format!("(SELECT CAST({count} AS DECIMAL(13,0)) FROM ({rows}) AS measured_rows)")
        };
        if matches_formula(node, &total(&quartiles))? {
            return Ok(Some((
                total(&target),
                DuckdbType::Decimal {
                    precision: 13,
                    scale: 0,
                },
            )));
        }
        let ratio = |rows: &str| {
            format!("100 * {count} / nullif(count(*), 0) FROM ({rows}) AS measured_rows")
        };
        let expected = format!(
            "(SELECT round(x, CASE WHEN x = 0 THEN 9 ELSE greatest(9, 9 - CAST(floor(log10(abs(x))) AS INTEGER)) END) FROM (SELECT {}) AS measured(x))",
            ratio(&quartiles)
        );
        if matches_formula(node, &expected)? && population(body) < PERCENT_POPULATION_LIMIT {
            let sql = format!(
                "(SELECT CASE WHEN x < 1 THEN ROUND(x, 10) ELSE ROUND(x, 9) END FROM (SELECT {}) AS measured(x))",
                ratio(&target)
            );
            return Ok(Some((sql, DuckdbType::Double)));
        }
    }
    Ok(None)
}
