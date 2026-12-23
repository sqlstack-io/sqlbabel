//! Compute third and fourth moments on the same half-unit grid as the source.

use serde_json::Value;
use sqlbabel_blocks::aggregates::main::higher_moment::higher_moment;
use sqlbabel_blocks::blocks::main::text_to_float::text_to_float;
use sqlbabel_blocks::blocks::models::TextFailure;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, guard_failure, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::constants::AGGREGATE_RULE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

pub(super) fn centered(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let args = &node["subscript"]["this"]["function"]["args"];
    let samples = &args[0]["array"]["expressions"][0]["function"]["args"][0]["function"];
    if !matches!(samples["name"].as_str(), Some("list")) {
        return Ok(None);
    }
    let arg = &samples["args"][0];
    let case = &arg["paren"]["this"]["case"];
    let column = arg
        .get("column")
        .unwrap_or(&case["whens"][0][0]["is_null"]["this"]["column"]);
    if column.is_null() {
        return Ok(None);
    }
    let (key, ty) = bound_column(column, input)?;
    let mut source = qualified(column)?;
    let mut target = format!("CAST(`{key}` AS DOUBLE)");
    let fixed = match ty {
        DuckdbType::Decimal { scale: 0, .. } if input.int_decimals.contains(&key) => true,
        DuckdbType::Double if !input.infinite.contains(&key) => false,
        DuckdbType::Varchar => {
            let failure = &case["else_"]["subscript"]["this"]["function"]["args"][1]["lambda"]["body"]
                ["case"]["else_"];
            let Some(message) = guard_failure(failure)? else {
                return Ok(None);
            };
            let Some((_, values)) = input.text_values.iter().find(|(k, _)| *k == key) else {
                return Ok(None);
            };
            for value in values {
                let Ok(_) = value.parse::<i32>() else {
                    return Ok(None);
                };
            }
            target = format!(
                "CASE WHEN `{key}` IS NULL THEN NULL ELSE COALESCE(TRY_CAST(`{key}` AS DOUBLE), RAISE_ERROR({})) END",
                string_literal(literal(message)?)
            );
            source = text_to_float(
                &source,
                (TextFailure::Text, false),
                &ProvenanceLog::default(),
            )
            .replace(
                &raised("sqlbabel:100038: Numeric value is not recognized"),
                &raised(literal(message)?),
            );
            false
        }
        _ => return Ok(None),
    };
    for name in ["SKEW", "KURTOSIS"] {
        if matches_formula(node, &higher_moment(name, &source, fixed).0)? {
            let _rule = log.rule(AGGREGATE_RULE);
            return Ok(Some(render(&target, matches!(name, "SKEW"), fixed)));
        }
    }
    Ok(None)
}

/// At most 1024 deviations of magnitude 1024 let fourth powers sum in BIGINT.
fn render(target: &str, skew: bool, fixed: bool) -> (String, DuckdbType) {
    let guard =
        "RAISE_ERROR('Expected bounded half-unit observations and mean with nonzero variance')";
    let (minimum, power, factor, divisor) = if skew {
        (3, "z * z * z", "n", "(n - 1) * (n - 2)")
    } else {
        (
            4,
            "z * z * z * z",
            "n * (n + 1)",
            "(n - 1) * (n - 2) * (n - 3)",
        )
    };
    let variance = if fixed {
        "((ss * 250000L + ((n - 1) DIV 2)) DIV (n - 1))"
    } else {
        "(ss / (4 * (n - 1)))"
    };
    let weight = format!("(({factor} * 1000000000000L + (({divisor}) DIV 2)) DIV ({divisor}))");
    let (result, ty) = if skew {
        let v = if fixed { "v / 1000000" } else { "v" };
        (
            format!("(CAST(mw AS DOUBLE) / 8000000000000L) / POW(SQRT({v}), 3)"),
            DuckdbType::Double,
        )
    } else if fixed {
        (
            fixed_kurtosis(),
            DuckdbType::Decimal {
                precision: 38,
                scale: 12,
            },
        )
    } else {
        ("(CAST(mw AS DOUBLE) / 16000000000000L) / (v * v) - 3 * (n - 1) * (n - 1) / ((n - 2) * (n - 3))".to_owned(), DuckdbType::Double)
    };
    let sql = format!(
        "TRANSFORM(ARRAY(COLLECT_LIST({target})), xs -> \
        TRANSFORM(ARRAY(CAST(SIZE(xs) AS BIGINT)), n -> CASE WHEN n < {minimum} THEN NULL WHEN n > 1024 THEN {guard} ELSE \
        TRANSFORM(ARRAY(TRANSFORM(xs, x -> CASE WHEN ABS(x) <= 256 AND 2 * x = FLOOR(2 * x) THEN CAST(2 * x AS BIGINT) ELSE {guard} END)), u -> \
        TRANSFORM(ARRAY(AGGREGATE(u, 0L, (s,x) -> s + x)), total -> CASE WHEN total % n <> 0 THEN {guard} ELSE \
        TRANSFORM(ARRAY(TRANSFORM(u, x -> x - (total DIV n))), d -> \
        TRANSFORM(ARRAY(AGGREGATE(d, 0L, (s,z) -> s + z * z)), ss -> CASE WHEN ss = 0 THEN {guard} ELSE \
        TRANSFORM(ARRAY({variance}), v -> TRANSFORM(ARRAY(CAST(AGGREGATE(d, 0L, (s,z) -> s + {power}) AS DECIMAL(20,0)) * {weight}), mw -> {result})[0])[0] \
        END)[0])[0] END)[0])[0] END)[0])[0]"
    );
    (sql, ty)
}

/// Divide before rescaling: the full numerator times 10^12 could exceed 38 digits.
fn fixed_kurtosis() -> String {
    let units = "CAST(mw DIV denom AS DECIMAL(20,0)) * 1000000000000L + \
        (((mw % denom) * 1000000000000L + 8 * CAST(v AS DECIMAL(20,0)) * v) DIV denom) - \
        ((3000000000000L * (n - 1) * (n - 1) + correction DIV 2) DIV correction)";
    format!(
        "TRANSFORM(ARRAY(16 * CAST(v AS DECIMAL(20,0)) * v), denom -> TRANSFORM(ARRAY((n - 2) * (n - 3)), correction -> CAST(CONCAT(CAST(({units}) AS STRING), 'E-12') AS DECIMAL(38,12)))[0])[0]"
    )
}
