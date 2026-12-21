use crate::duckdb::analysis::main::analyze::analyze;
use crate::duckdb::conversion::models::DuckdbOptions;
use crate::duckdb::conversion::tests::test_types::{
    ConvertTestCase, RefuseTestCase, ReliedTestCase,
};

/// Three rows in two groups of `g`, with a NULL `x` and `d`; `ordinal` is the only column of distinct values.
const FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, CAST('a' AS VARCHAR) AS g, CAST(3 AS BIGINT) AS x, CAST(1.5 AS DOUBLE) AS d UNION ALL SELECT 2, CAST('a' AS VARCHAR), CAST(NULL AS BIGINT), CAST(NULL AS DOUBLE) UNION ALL SELECT 3, CAST('b' AS VARCHAR), CAST(-7 AS BIGINT), CAST(0.5 AS DOUBLE)) ";
/// The fixture as BigQuery SQL.
const BIGQUERY_FIXTURE: &str = "WITH input AS (SELECT * FROM UNNEST([STRUCT(1 AS ordinal, 'a' AS g, 3 AS x, 1.5 AS d), STRUCT(2, 'a', CAST(NULL AS INT64), CAST(NULL AS FLOAT64)), STRUCT(3, 'b', -7, 0.5)])) ";

#[test]
fn given_statistic_rounding_allowed_when_grouping_then_only_complete_pairs_contribute() {
    let options = DuckdbOptions {
        statistic_rounding: true,
        float_sum_any_order: true,
        uncompensated_sum: true,
        array_agg_any_order: true,
        listagg_any_order: true,
        ..DuckdbOptions::default()
    };
    let test_cases = [
        ReliedTestCase {
            description: "a NULL response removes the corresponding predictor from the variance",
            query: "SELECT regr_slope(d, ordinal) AS r FROM input",
            expected_sql: "SELECT IEEE_DIVIDE(COVAR_POP(d, CAST(ordinal AS FLOAT64)), VAR_POP(IF((d) IS NULL, NULL, CAST(ordinal AS FLOAT64)))) AS r FROM input",
            expected_divergences: &["float_sum_any_order"],
        },
        ReliedTestCase {
            description: "entropy with repeated keys filters before collecting them",
            query: "SELECT entropy(g) FILTER (WHERE ordinal > 1) AS r FROM input",
            expected_sql: "SELECT sqlbabel_entropy(ARRAY_AGG(CAST(IF(ordinal > 1, g, NULL) AS STRING) IGNORE NULLS)) AS r FROM input",
            expected_divergences: &["statistic_rounding"],
        },
        ReliedTestCase {
            description: "the upper endpoint takes the last sample without interpolating beyond it",
            query: "SELECT quantile_cont(d, 1) AS r FROM input",
            expected_sql: "SELECT sqlbabel_statistic(ARRAY_AGG(d IGNORE NULLS), 'quantile_cont', 1.0) AS r FROM input",
            expected_divergences: &["statistic_rounding"],
        },
        ReliedTestCase {
            description: "sem divides the population standard deviation by the square root of the non-null count",
            query: "SELECT sem(d) AS r FROM input",
            expected_sql: "SELECT SAFE_DIVIDE(STDDEV_POP(d), SQRT(COUNT(d))) AS r FROM input",
            expected_divergences: &["statistic_rounding"],
        },
        ReliedTestCase {
            description: "compensated sums use the target's ordinary sum only when allowed",
            query: "SELECT fsum(d) AS r FROM input",
            expected_sql: "SELECT SUM(d) AS r FROM input",
            expected_divergences: &["uncompensated_sum"],
        },
        ReliedTestCase {
            description: "an unordered string accepts concatenation order",
            query: "SELECT string_agg(g) AS r FROM input",
            expected_sql: "SELECT STRING_AGG(g, ',') AS r FROM input",
            expected_divergences: &["listagg_any_order"],
        },
    ];
    for test_case in test_cases {
        let sql = format!("{FIXTURE}{}", test_case.query);
        assert!(
            analyze(&sql, DuckdbOptions::default()).is_err(),
            "{}",
            test_case.description
        );
        let converted = analyze(&sql, options)
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted.sql,
            format!("{BIGQUERY_FIXTURE}{}", test_case.expected_sql),
            "{}",
            test_case.description
        );
        assert!(
            converted
                .provenance
                .divergences
                .contains_key(test_case.expected_divergences[0]),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_duckdb_aggregates_when_converted_to_bigquery_then_groups_and_filters_keep_duckdbs_rows() {
    let test_cases = [
        ConvertTestCase {
            description: "ordering by the count alias cannot turn the tuple reference into a nested aggregate",
            query: "SELECT g, count(DISTINCT CASE WHEN x > 0 THEN (x,d) END) AS pair FROM input GROUP BY g ORDER BY pair",
            expected_sql: "SELECT g, COUNT(pair1) AS pair FROM (SELECT DISTINCT g, CASE WHEN x > 0 THEN (x, d) END AS pair1 FROM input) GROUP BY g ORDER BY COUNT(pair1) NULLS LAST",
        },
        ConvertTestCase {
            description: "the tuple name skips both grouping and count aliases regardless of case",
            query: "SELECT g AS PaIr, count(DISTINCT (x,d)) AS pair1 FROM input GROUP BY g ORDER BY pair1",
            expected_sql: "SELECT g AS PaIr, COUNT(pair2) AS pair1 FROM (SELECT DISTINCT g, (x, d) AS pair2 FROM input) GROUP BY g ORDER BY COUNT(pair2) NULLS LAST",
        },
        ConvertTestCase {
            description: "a NULL tuple keeps its group without contributing to the count",
            query: "SELECT input.g AS g, count(DISTINCT CASE WHEN x IS NOT NULL THEN (x, d) END) AS n FROM input GROUP BY input.g ORDER BY input.g",
            expected_sql: "SELECT g, COUNT(pair) AS n FROM (SELECT DISTINCT g, CASE WHEN x IS NOT NULL THEN (x, d) END AS pair FROM input) GROUP BY g ORDER BY g NULLS LAST",
        },
        ConvertTestCase {
            description: "an unguarded tuple containing a NULL is still a value",
            query: "SELECT count(DISTINCT (x, g)) AS n FROM input",
            expected_sql: "SELECT COUNT(pair) AS n FROM (SELECT DISTINCT (x, g) AS pair FROM input)",
        },
        ConvertTestCase {
            description: "HAVING reads the input column hidden by the sum",
            query: "SELECT g, sum(x) AS x FROM input GROUP BY g HAVING max(x) > 2",
            expected_sql: "SELECT g, SUM(input.x) AS x FROM input GROUP BY g HAVING MAX(input.x) > 2",
        },
        ConvertTestCase {
            description: "a bare HAVING alias and an aggregate operand refer to different values",
            query: "SELECT g, min(x) AS x FROM input AS t GROUP BY g HAVING x > 1 AND max(x) > 1",
            expected_sql: "SELECT g, MIN(t.x) AS x FROM input AS t GROUP BY g HAVING (x > 1) AND (MAX(t.x) > 1)",
        },
        ConvertTestCase {
            description: "sorting by a shadowing aggregate does not rebind the HAVING alias",
            query: "SELECT g, min(x) AS x FROM input AS t GROUP BY g HAVING x > 1 ORDER BY x",
            expected_sql: "SELECT g, MIN(t.x) AS x FROM input AS t GROUP BY g HAVING x > 1 ORDER BY MIN(t.x) NULLS LAST",
        },
        ConvertTestCase {
            description: "a repeated aggregate in ORDER BY keeps the relation alias",
            query: "SELECT t.g, sum(t.x) AS x FROM input AS t GROUP BY t.g ORDER BY sum(t.x)",
            expected_sql: "SELECT g, SUM(t.x) AS x FROM input AS t GROUP BY g ORDER BY SUM(t.x) NULLS LAST",
        },
        ConvertTestCase {
            description: "expanding a sort alias preserves the aggregate input",
            query: "SELECT g, sum(x) AS x FROM input GROUP BY g ORDER BY x",
            expected_sql: "SELECT g, SUM(input.x) AS x FROM input GROUP BY g ORDER BY SUM(input.x) NULLS LAST",
        },
        ConvertTestCase {
            description: "distinct keys stay uniform in each group after filtering",
            query: "SELECT g, entropy(ordinal) FILTER (WHERE x IS NOT NULL) AS r FROM input GROUP BY g",
            expected_sql: "SELECT g, [0.0, 0.0, 1.0, 1.584962500721156][OFFSET(COUNT(DISTINCT IF(x IS NOT NULL, ordinal, NULL)))] AS r FROM input GROUP BY g",
        },
        ConvertTestCase {
            description: "ordered mode ranks non-NULL frequencies before breaking ties by descending value",
            query: "SELECT mode() WITHIN GROUP (ORDER BY x DESC) AS r FROM input",
            expected_sql: "SELECT ARRAY_AGG(x ORDER BY freq DESC, x DESC LIMIT 1)[SAFE_OFFSET(0)] AS r FROM (SELECT x, COUNT(x) AS freq FROM input GROUP BY x)",
        },
        ConvertTestCase {
            description: "each group votes separately and retains its NULL bucket",
            query: "SELECT g, mode() WITHIN GROUP (ORDER BY x) AS r FROM input GROUP BY g ORDER BY g",
            expected_sql: "SELECT g, ARRAY_AGG(x ORDER BY freq DESC, x IS NULL, x LIMIT 1)[SAFE_OFFSET(0)] AS r FROM (SELECT g, x, COUNT(x) AS freq FROM input GROUP BY g, x) GROUP BY g ORDER BY g NULLS LAST",
        },
        ConvertTestCase {
            description: "GROUP BY, HAVING and ORDER BY over a group key keep their places",
            query: "SELECT g, sum(x) AS r FROM input GROUP BY g HAVING count(*) > 1 ORDER BY g",
            expected_sql: "SELECT g, SUM(x) AS r FROM input GROUP BY g HAVING COUNT(*) > 1 ORDER BY g",
        },
        ConvertTestCase {
            description: "sum of a DECIMAL is NUMERIC's exact sum, which raises past 29 digits before the point where DuckDB's DECIMAL(38,s) does not",
            query: "SELECT sum(CAST(ordinal AS DECIMAL(15,2))) AS r FROM input",
            expected_sql: "SELECT SUM(CAST(ordinal AS NUMERIC)) AS r FROM input",
        },
        ConvertTestCase {
            description: "FILTER keeps only the rows its condition holds for, NULL where it does not",
            query: "SELECT count(*) FILTER (WHERE x > 0) AS a, count(DISTINCT x) FILTER (WHERE x > 0) AS b FROM input",
            expected_sql: "SELECT COUNTIF(x > 0) AS a, COUNT(DISTINCT IF(x > 0, x, NULL)) AS b FROM input",
        },
        ConvertTestCase {
            description: "countif sums its condition as integers, NULL where no row's condition is TRUE or FALSE, as DuckDB returns",
            query: "SELECT countif(x > 0) AS a, count_if(x > 0) FILTER (WHERE g = 'a') AS b FROM input",
            expected_sql: "SELECT SUM(CAST(x > 0 AS INT64)) AS a, SUM(IF(g = 'a', CAST(x > 0 AS INT64), NULL)) AS b FROM input",
        },
        ConvertTestCase {
            description: "a grouping set's NULL key sorts last as in DuckDB, though no fixture row holds a NULL g",
            query: "SELECT g, count(*) AS r FROM input GROUP BY ROLLUP (g) ORDER BY g",
            expected_sql: "SELECT g, COUNT(*) AS r FROM input GROUP BY ROLLUP (g) ORDER BY g NULLS LAST",
        },
        ConvertTestCase {
            description: "GROUP BY ALL keys every select-list item without an aggregate",
            query: "SELECT g, count(x) AS r FROM input GROUP BY ALL",
            expected_sql: "SELECT g, COUNT(x) AS r FROM input GROUP BY g",
        },
        ConvertTestCase {
            description: "GROUP BY ALL keys an item only where it reads a column, so constants beside a key are no keys",
            query: "SELECT g, 1 + 1 AS k, 'z' AS z, count(x) AS r FROM input GROUP BY ALL",
            expected_sql: "SELECT g, 2 AS k, 'z' AS z, COUNT(x) AS r FROM input GROUP BY g",
        },
        ConvertTestCase {
            description: "GROUP BY ALL over constants and aggregates keys nothing, so the block keeps one row",
            query: "SELECT 'z' AS z, count(x) AS r FROM input GROUP BY ALL",
            expected_sql: "SELECT 'z' AS z, COUNT(x) AS r FROM input",
        },
        ConvertTestCase {
            description: "a grouping set naming an output groups by that output's expression",
            query: "SELECT g, x > 0 AS p, count(*) AS r FROM input GROUP BY GROUPING SETS ((g), (p), ())",
            expected_sql: "SELECT g, x > 0 AS p, COUNT(*) AS r FROM input GROUP BY GROUPING SETS ((g), (x > 0), ())",
        },
        ConvertTestCase {
            description: "grouping_id sets its first argument's bit highest, as DuckDB does",
            query: "SELECT grouping_id(g, x) AS r FROM input GROUP BY CUBE (g, x)",
            expected_sql: "SELECT (GROUPING(g) << 1) | GROUPING(x) AS r FROM input GROUP BY CUBE (g, x)",
        },
        ConvertTestCase {
            description: "quantile_disc picks the ceil(n * q)th smallest value in integers, as DuckDB does for a decimal q",
            query: "SELECT quantile_disc(x, 0.28) AS a, quantile(x, 0.5) AS b, quantile_disc(x, 0) AS c FROM input",
            expected_sql: "SELECT ARRAY_AGG(x IGNORE NULLS ORDER BY x)[ORDINAL(GREATEST(DIV(COUNT(x) * 7 + 24, 25), 1))] AS a, ARRAY_AGG(x IGNORE NULLS ORDER BY x)[ORDINAL(GREATEST(DIV(COUNT(x) + 1, 2), 1))] AS b, ARRAY_AGG(x IGNORE NULLS ORDER BY x)[ORDINAL(1)] AS c FROM input",
        },
        ConvertTestCase {
            description: "median and quantile_cont at 0.5 average the two middle integers as DOUBLEs, each cast before adding so the sum cannot overflow",
            query: "SELECT median(x) AS a, quantile_cont(x, 0.5) AS b FROM input",
            expected_sql: "SELECT (CAST(ARRAY_AGG(x IGNORE NULLS ORDER BY x)[SAFE_OFFSET(DIV(COUNT(x) - 1, 2))] AS FLOAT64) + CAST(ARRAY_AGG(x IGNORE NULLS ORDER BY x)[SAFE_OFFSET(DIV(COUNT(x), 2))] AS FLOAT64)) / 2 AS a, (CAST(ARRAY_AGG(x IGNORE NULLS ORDER BY x)[SAFE_OFFSET(DIV(COUNT(x) - 1, 2))] AS FLOAT64) + CAST(ARRAY_AGG(x IGNORE NULLS ORDER BY x)[SAFE_OFFSET(DIV(COUNT(x), 2))] AS FLOAT64)) / 2 AS b FROM input",
        },
        ConvertTestCase {
            description: "median of a decimal truncates the mean of the two middle values to its scale, toward zero as DuckDB does",
            query: "SELECT median(CAST(ordinal AS DECIMAL(15,3))) AS r FROM input",
            expected_sql: "SELECT TRUNC((ARRAY_AGG(CAST(ordinal AS NUMERIC) IGNORE NULLS ORDER BY CAST(ordinal AS NUMERIC))[SAFE_OFFSET(DIV(COUNT(CAST(ordinal AS NUMERIC)) - 1, 2))] + ARRAY_AGG(CAST(ordinal AS NUMERIC) IGNORE NULLS ORDER BY CAST(ordinal AS NUMERIC))[SAFE_OFFSET(DIV(COUNT(CAST(ordinal AS NUMERIC)), 2))]) / 2, 3) AS r FROM input",
        },
        ConvertTestCase {
            description: "median of a DECIMAL of 16 to 18 digits takes an odd count's middle value, else DuckDB's mean in doubles over the unscaled integers, truncated",
            query: "SELECT median(v) AS r FROM (SELECT CAST(x AS DECIMAL(18,3)) AS v FROM input)",
            expected_sql: "SELECT IF(MOD(COUNT(v), 2) = 1, ARRAY_AGG(v IGNORE NULLS ORDER BY v)[SAFE_OFFSET(DIV(COUNT(v) - 1, 2))], CAST(TRUNC(CAST(CAST(ARRAY_AGG(v IGNORE NULLS ORDER BY v)[SAFE_OFFSET(DIV(COUNT(v) - 1, 2))] * 1000 AS INT64) AS FLOAT64) + (CAST(CAST(ARRAY_AGG(v IGNORE NULLS ORDER BY v)[SAFE_OFFSET(DIV(COUNT(v), 2))] * 1000 AS INT64) AS FLOAT64) - CAST(CAST(ARRAY_AGG(v IGNORE NULLS ORDER BY v)[SAFE_OFFSET(DIV(COUNT(v) - 1, 2))] * 1000 AS INT64) AS FLOAT64)) * 0.5) AS NUMERIC) / 1000) AS r FROM (SELECT WITH(v AS CAST(x AS NUMERIC), IF(v NOT BETWEEN -999999999999999 AND 999999999999999, ERROR('numeric overflow casting to DECIMAL(18,3)'), v)) AS v FROM input)",
        },
        ConvertTestCase {
            description: "median of DISTINCT integers averages the distinct middle values",
            query: "SELECT median(DISTINCT x) AS r FROM input",
            expected_sql: "SELECT (CAST(ARRAY_AGG(DISTINCT x IGNORE NULLS ORDER BY x)[SAFE_OFFSET(DIV(COUNT(DISTINCT x) - 1, 2))] AS FLOAT64) + CAST(ARRAY_AGG(DISTINCT x IGNORE NULLS ORDER BY x)[SAFE_OFFSET(DIV(COUNT(DISTINCT x), 2))] AS FLOAT64)) / 2 AS r FROM input",
        },
        ConvertTestCase {
            description: "median of DOUBLEs adds the halves of the two middle values with NaN sorted last, raising on zeros of both signs and on values whose halves round",
            query: "SELECT median(d) AS r FROM input",
            expected_sql: "SELECT CASE WHEN ARRAY_AGG(d IGNORE NULLS ORDER BY IS_NAN(d), d)[SAFE_OFFSET(DIV(COUNT(d) - 1, 2))] = 0 AND ARRAY_AGG(d IGNORE NULLS ORDER BY IS_NAN(d), d)[SAFE_OFFSET(DIV(COUNT(d), 2))] = 0 AND MIN(IF(d = 0, IEEE_DIVIDE(1, d), NULL)) <> MAX(IF(d = 0, IEEE_DIVIDE(1, d), NULL)) THEN ERROR('DuckDB returns either signed zero where the median reaches a zero the values hold with both signs') WHEN COUNTIF(d <> 0 AND ABS(d) < 4.450147717014403e-308) > 0 THEN ERROR('float_sum_order: BigQuery takes the median of these DOUBLE values as DuckDB does only where none lies between zero and 2^-1021, whose halves may round') ELSE ARRAY_AGG(d IGNORE NULLS ORDER BY IS_NAN(d), d)[SAFE_OFFSET(DIV(COUNT(d) - 1, 2))] * 0.5 + ARRAY_AGG(d IGNORE NULLS ORDER BY IS_NAN(d), d)[SAFE_OFFSET(DIV(COUNT(d), 2))] * 0.5 END AS r FROM input",
        },
        ConvertTestCase {
            description: "quantile_disc of DOUBLEs sorts NaN last and raises where it picks a zero the values hold with both signs",
            query: "SELECT quantile_disc(d, 0.5) AS r FROM input",
            expected_sql: "SELECT IF(ARRAY_AGG(d IGNORE NULLS ORDER BY IS_NAN(d), d)[ORDINAL(GREATEST(DIV(COUNT(d) + 1, 2), 1))] = 0 AND MIN(IF(d = 0, IEEE_DIVIDE(1, d), NULL)) <> MAX(IF(d = 0, IEEE_DIVIDE(1, d), NULL)), ERROR('DuckDB returns either signed zero where a quantile picks a zero the values hold with both signs'), ARRAY_AGG(d IGNORE NULLS ORDER BY IS_NAN(d), d)[ORDINAL(GREATEST(DIV(COUNT(d) + 1, 2), 1))]) AS r FROM input",
        },
        ConvertTestCase {
            description: "quantile of a list of known quantiles is the list of their picks, NULL where no value is left",
            query: "SELECT quantile(x, [0.25, 0.75]) AS r FROM input",
            expected_sql: "SELECT IFNULL(IF(COUNT(x) = 0, NULL, [ARRAY_AGG(x IGNORE NULLS ORDER BY x)[ORDINAL(GREATEST(DIV(COUNT(x) + 3, 4), 1))], ARRAY_AGG(x IGNORE NULLS ORDER BY x)[ORDINAL(GREATEST(DIV(COUNT(x) * 3 + 3, 4), 1))]]), ERROR('BigQuery returns a NULL array as an empty one, so a NULL list cannot be returned')) AS r FROM input",
        },
        ConvertTestCase {
            description: "percentile_disc WITHIN GROUP ordered DESC counts from the largest value, and percentile_cont at 0.5 is the median",
            query: "SELECT percentile_disc(0.25) WITHIN GROUP (ORDER BY x DESC) AS a, percentile_cont(0.5) WITHIN GROUP (ORDER BY x) AS b FROM input",
            expected_sql: "SELECT ARRAY_AGG(x IGNORE NULLS ORDER BY x DESC)[ORDINAL(GREATEST(DIV(COUNT(x) + 3, 4), 1))] AS a, (CAST(ARRAY_AGG(x IGNORE NULLS ORDER BY x)[SAFE_OFFSET(DIV(COUNT(x) - 1, 2))] AS FLOAT64) + CAST(ARRAY_AGG(x IGNORE NULLS ORDER BY x)[SAFE_OFFSET(DIV(COUNT(x), 2))] AS FLOAT64)) / 2 AS b FROM input",
        },
        ConvertTestCase {
            description: "GROUP BY ALL leaves an ordered-set aggregate out of the keys",
            query: "SELECT g, percentile_cont(0.5) WITHIN GROUP (ORDER BY x) AS r FROM input GROUP BY ALL",
            expected_sql: "SELECT g, (CAST(ARRAY_AGG(x IGNORE NULLS ORDER BY x)[SAFE_OFFSET(DIV(COUNT(x) - 1, 2))] AS FLOAT64) + CAST(ARRAY_AGG(x IGNORE NULLS ORDER BY x)[SAFE_OFFSET(DIV(COUNT(x), 2))] AS FLOAT64)) / 2 AS r FROM input GROUP BY g",
        },
        ConvertTestCase {
            description: "string_agg ordered by a column of distinct values joins in that order",
            query: "SELECT string_agg(g, '-' ORDER BY ordinal DESC) AS r FROM input",
            expected_sql: "SELECT STRING_AGG(g, '-' ORDER BY ordinal DESC) AS r FROM input",
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted.sql,
            format!("{BIGQUERY_FIXTURE}{}", test_case.expected_sql),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_aggregate_whose_result_rows_could_differ_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "avg of a DECIMAL beside another aggregate of a grouped block, which DuckDB's optimizer may rewrite as sum / count",
            query: "SELECT g, avg(CAST(ordinal AS DECIMAL(15,2))) AS r, count(*) AS n FROM input GROUP BY g",
            expected_reason: "beside another aggregate",
        },
        RefuseTestCase {
            description: "GROUP BY ALL over a lambda, whose reading a column no rule decides",
            query: "SELECT list_transform([1, 2], v -> v + 1) AS l, count(x) AS r FROM input GROUP BY ALL",
            expected_reason: "keys an item only where it reads a column",
        },
        RefuseTestCase {
            description: "string_agg ordered by a key with ties joins tied rows in arrival order",
            query: "SELECT string_agg(CAST(x AS VARCHAR) ORDER BY g) AS r FROM input",
            expected_reason: "leaves ties",
        },
        RefuseTestCase {
            description: "first ordered by a key with ties takes a tied row in arrival order",
            query: "SELECT first(x ORDER BY g) AS r FROM input",
            expected_reason: "leaves ties",
        },
        RefuseTestCase {
            description: "quantile_cont at 0.25, where DuckDB's interpolation rounds once or twice as it was built",
            query: "SELECT quantile_cont(x, 0.25) AS r FROM input",
            expected_reason: "fuses the multiply and add",
        },
        RefuseTestCase {
            description: "a variance, whose accumulation order BigQuery does not publish",
            query: "SELECT var_pop(d) AS r FROM input",
            expected_reason: "unpublished accumulation order",
        },
        RefuseTestCase {
            description: "a kurtosis, refused alike",
            query: "SELECT kurtosis(x) AS r FROM input",
            expected_reason: "unpublished accumulation order",
        },
        RefuseTestCase {
            description: "lttb, whose each pick depends on the last",
            query: "SELECT lttb(x, x, 3) AS r FROM input",
            expected_reason: "depends on the last",
        },
        RefuseTestCase {
            description: "median of a DECIMAL past 18 digits, which DuckDB holds in a HUGEINT it interpolates otherwise",
            query: "SELECT median(CAST(x AS DECIMAL(19,3))) AS r FROM input",
            expected_reason: "at most 18 digits",
        },
        RefuseTestCase {
            description: "mad stays refused without the rounding opt-in",
            query: "SELECT mad(d) AS b FROM input",
            expected_reason: "refuses an aggregate inside UNNEST",
        },
        RefuseTestCase {
            description: "deduplication cannot preserve a decimal count's result scale",
            query: "SELECT CAST(count(DISTINCT (x,g)) AS DECIMAL(18,0)) AS n FROM input",
            expected_reason: "NUMERIC(38,9), not DECIMAL(18,0)",
        },
        RefuseTestCase {
            description: "a projected subquery key cannot preserve a decimal count's result scale",
            query: "SELECT CAST(count(*) AS DECIMAL(18,0)) AS n, list_transform([input.g], lambda v: v)[1] AS g FROM input GROUP BY 2",
            expected_reason: "NUMERIC(38,9), not DECIMAL(18,0)",
        },
        RefuseTestCase {
            description: "swapped aliases must not capture a qualified sort key",
            query: "SELECT g AS x, x AS g, count(DISTINCT (x,g)) AS n FROM input GROUP BY g,x ORDER BY input.g",
            expected_reason: "separate distinct projection",
        },
        RefuseTestCase {
            description: "a count alias must not capture a qualified group key",
            query: "SELECT t.g AS k, count(DISTINCT (x,g)) AS G FROM input t GROUP BY t.g ORDER BY t.g",
            expected_reason: "separate distinct projection",
        },
        RefuseTestCase {
            description: "deduplicating before a sibling count would lose rows",
            query: "SELECT count(*) AS n, count(DISTINCT (x, g)) AS r FROM input",
            expected_reason: "separate distinct projection",
        },
        RefuseTestCase {
            description: "a second aggregate still needs the original rows",
            query: "SELECT count(*) AS n, mode() WITHIN GROUP (ORDER BY x) AS r FROM input",
            expected_reason: "no rule converts mode WITHIN GROUP",
        },
        RefuseTestCase {
            description: "reservoir_quantile of a sample size known only when the query runs",
            query: "SELECT reservoir_quantile(x, 0.5, ordinal) AS r FROM input",
            expected_reason: "other than a known number",
        },
        RefuseTestCase {
            description: "list without ORDER BY lists values in arrival order",
            query: "SELECT list(x) AS r FROM input",
            expected_reason: "add ORDER BY",
        },
        RefuseTestCase {
            description: "list with FILTER, which BigQuery's ARRAY_AGG cannot drop rows for",
            query: "SELECT list(x ORDER BY ordinal) FILTER (WHERE x > 0) AS r FROM input",
            expected_reason: "DISTINCT or FILTER",
        },
        RefuseTestCase {
            description: "arg_max_null with a count, which DuckDB rejects",
            query: "SELECT arg_max_null(x, ordinal, 2) AS r FROM input",
            expected_reason: "with 3 arguments",
        },
        RefuseTestCase {
            description: "string_agg without ORDER BY joins in arrival order",
            query: "SELECT string_agg(g) AS r FROM input",
            expected_reason: "add ORDER BY",
        },
        RefuseTestCase {
            description: "an aggregate in WHERE computes over no group",
            query: "SELECT x AS r FROM input WHERE sum(x) > 0",
            expected_reason: "computes over no group",
        },
        RefuseTestCase {
            description: "a DOUBLE key groups -0.0 and 0.0 under whichever DuckDB meets first",
            query: "SELECT d, count(*) AS r FROM input GROUP BY d",
            expected_reason: "no rule groups by a DOUBLE",
        },
        RefuseTestCase {
            description: "quantile_disc of a DOUBLE quantile, which DuckDB rounds in floating point",
            query: "SELECT quantile_disc(x, CAST(0.28 AS DOUBLE)) AS r FROM input",
            expected_reason: "written as a decimal",
        },
        RefuseTestCase {
            description: "avg of a DECIMAL with 5 places, whose count would have to stay below 1",
            query: "SELECT avg(CAST(ordinal AS DECIMAL(15,5))) AS r FROM input",
            expected_reason: "decimals of at most 4 places",
        },
        RefuseTestCase {
            description: "decimal_average past 18 digits, whose 128-bit sum DuckDB can overflow where BIGNUMERIC does not",
            query: "SELECT decimal_average(CAST(ordinal AS DECIMAL(20,2))) AS r FROM input",
            expected_reason: "at most 18 digits",
        },
        RefuseTestCase {
            description: "weighted_avg with FILTER, which DuckDB's macro applies to neither sum alone",
            query: "SELECT weighted_avg(x, ordinal) FILTER (WHERE x > 0) AS r FROM input",
            expected_reason: "weighted_avg with DISTINCT, FILTER or a window",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .map(|converted| converted.sql)
        .expect_err(test_case.description);
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refusal.reason
        );
    }
}

#[test]
fn given_duckdb_aggregates_picking_one_rows_value_when_converted_then_only_an_unordered_pick_or_a_tie_relies_on_a_divergence()
 {
    let test_cases = [
        ReliedTestCase {
            description: "first, last and any_value without ORDER BY return one of the group's values",
            query: "SELECT first(x) AS a, last(x) AS b, any_value(x) FILTER (WHERE x > 0) AS c FROM input",
            expected_sql: "SELECT ANY_VALUE(x) AS a, ANY_VALUE(x) AS b, ANY_VALUE(IF(x > 0, x, NULL)) AS c FROM input",
            expected_divergences: &["row_choice"],
        },
        ReliedTestCase {
            description: "first and last ordered by distinct values take the first and last row, NULL or not",
            query: "SELECT first(x ORDER BY ordinal) AS a, last(x ORDER BY ordinal) AS b FROM input",
            expected_sql: "SELECT ARRAY_AGG(x ORDER BY ordinal LIMIT 1)[SAFE_OFFSET(0)] AS a, ARRAY_AGG(x ORDER BY ordinal DESC LIMIT 1)[SAFE_OFFSET(0)] AS b FROM input",
            expected_divergences: &[],
        },
        ReliedTestCase {
            description: "last ordered by a nullable value reverses DuckDB's NULLS LAST to NULLs first",
            query: "SELECT first(x ORDER BY x) AS a, last(x ORDER BY x) AS b FROM input",
            expected_sql: "SELECT ARRAY_AGG(x ORDER BY x IS NULL, x LIMIT 1)[SAFE_OFFSET(0)] AS a, ARRAY_AGG(x ORDER BY x IS NULL DESC, x DESC LIMIT 1)[SAFE_OFFSET(0)] AS b FROM input",
            expected_divergences: &[],
        },
        ReliedTestCase {
            description: "list ordered by its own values keeps NULLs last, and a result column's list raises on a NULL element or a NULL list",
            query: "SELECT list(x ORDER BY x) AS r FROM input",
            expected_sql: "SELECT IFNULL(ARRAY_AGG(x ORDER BY x IS NULL, x), ERROR('BigQuery returns a NULL array as an empty one, so a NULL list cannot be returned')) AS r FROM input",
            expected_divergences: &["null_element_raise", "null_list_raise"],
        },
        ReliedTestCase {
            description: "reservoir_quantile takes the value at floor((n - 1) * q), in integers for a binary q and in FLOAT64 as DuckDB for another, raising past the reservoir",
            query: "SELECT reservoir_quantile(x, 0.5) AS a, reservoir_quantile(x, 0.3, 100) AS b FROM input",
            expected_sql: "SELECT IF(COUNT(x) > 8192, ERROR('DuckDB\\'s reservoir_quantile samples at random past its reservoir of 8192 values, and this group holds more'), ARRAY_AGG(x IGNORE NULLS ORDER BY x)[SAFE_OFFSET(DIV(COUNT(x) - 1, 2))]) AS a, IF(COUNT(x) > 100, ERROR('DuckDB\\'s reservoir_quantile samples at random past its reservoir of 100 values, and this group holds more'), ARRAY_AGG(x IGNORE NULLS ORDER BY x)[SAFE_OFFSET(CAST(FLOOR((COUNT(x) - 1) * 0.3) AS INT64))]) AS b FROM input",
            expected_divergences: &["reservoir_raise"],
        },
        ReliedTestCase {
            description: "min of DOUBLEs skips NaN, which DuckDB orders above every number and BigQuery's MIN returns, and raises on a zero both signs tie at",
            query: "SELECT min(d) AS r FROM input",
            expected_sql: "SELECT IF(IFNULL(MIN(IF(IS_NAN(d), NULL, d)), MAX(d)) = 0 AND MIN(IF(d = 0, IEEE_DIVIDE(1, d), NULL)) <> MAX(IF(d = 0, IEEE_DIVIDE(1, d), NULL)), ERROR('DuckDB returns either signed zero where min or max reaches a zero the values hold with both signs'), IFNULL(MIN(IF(IS_NAN(d), NULL, d)), MAX(d))) AS r FROM input",
            expected_divergences: &["zero_sign_ties"],
        },
        ReliedTestCase {
            description: "unordered mode preserves BIGINT keys as text and raises on distinct tied winners",
            query: "SELECT mode(x) AS r FROM input",
            expected_sql: "SELECT CAST(sqlbabel_mode(ARRAY_AGG(CAST(x AS STRING) IGNORE NULLS)) AS INT64) AS r FROM input",
            expected_divergences: &["mode_ties"],
        },
        ReliedTestCase {
            description: "arg_max skips a NULL value and arg_min_null keeps it, deciding by distinct values with no guard",
            query: "SELECT arg_max(x, ordinal) AS a, arg_min_null(x, ordinal) AS b FROM input",
            expected_sql: "SELECT ARRAY_AGG(x IGNORE NULLS ORDER BY ordinal DESC LIMIT 1)[SAFE_OFFSET(0)] AS a, ARRAY_AGG(x ORDER BY ordinal LIMIT 1)[SAFE_OFFSET(0)] AS b FROM input",
            expected_divergences: &[],
        },
        ReliedTestCase {
            description: "arg_max deciding by a nullable value skips rows where it is NULL and raises on tied rows of several values",
            query: "SELECT arg_max(ordinal, x) AS r FROM input",
            expected_sql: "SELECT IF(ARRAY_AGG(IF(x IS NULL, NULL, ordinal) IGNORE NULLS ORDER BY x DESC, ordinal LIMIT 1)[SAFE_OFFSET(0)] IS DISTINCT FROM ARRAY_AGG(IF(x IS NULL, NULL, ordinal) IGNORE NULLS ORDER BY x DESC, ordinal DESC LIMIT 1)[SAFE_OFFSET(0)], ERROR('DuckDB returns the value of any one of the rows tying on the value deciding arg_max or arg_min, and these rows hold several values'), ARRAY_AGG(IF(x IS NULL, NULL, ordinal) IGNORE NULLS ORDER BY x DESC, ordinal LIMIT 1)[SAFE_OFFSET(0)]) AS r FROM input",
            expected_divergences: &["arg_max_ties"],
        },
        ReliedTestCase {
            description: "avg of integers divides the sum by the count below 2,048 values and a sum of 2^53, where DuckDB's second rounding agrees",
            query: "SELECT avg(x) AS r FROM input",
            expected_sql: "SELECT IF(COUNT(x) < 2048 AND IFNULL(ABS(SUM(x)), 0) < 9007199254740992, SUM(x) / COUNT(x), ERROR('average_rounding_raise: BigQuery averages as DuckDB does only for fewer than 2,048 integers and a sum, scaled to a whole number for a DECIMAL, below 2^53')) AS r FROM input",
            expected_divergences: &["average_rounding_raise", "int64_raise"],
        },
        ReliedTestCase {
            description: "avg of a DECIMAL under GROUP BY ALL over aggregates alone, which DuckDB treats as no grouping, takes the whole-table path",
            query: "SELECT avg(CAST(ordinal AS DECIMAL(15,2))) AS r FROM input GROUP BY ALL",
            expected_sql: "SELECT IF(IFNULL(ABS(SUM(CAST(ordinal AS NUMERIC))), 0) < 90071992547409.92, CAST(SUM(CAST(ordinal AS NUMERIC)) * 100 AS FLOAT64) / 100 / COUNT(CAST(ordinal AS NUMERIC)), ERROR('average_rounding_raise: BigQuery averages as DuckDB does only for fewer than 2,048 integers and a sum, scaled to a whole number for a DECIMAL, below 2^53')) AS r FROM input",
            expected_divergences: &["average_rounding_raise"],
        },
        ReliedTestCase {
            description: "avg of a DECIMAL under GROUP BY ALL beside a constant, which DuckDB does not key, takes the whole-table path",
            query: "SELECT 1 AS k, avg(CAST(ordinal AS DECIMAL(15,2))) AS r FROM input GROUP BY ALL",
            expected_sql: "SELECT 1 AS k, IF(IFNULL(ABS(SUM(CAST(ordinal AS NUMERIC))), 0) < 90071992547409.92, CAST(SUM(CAST(ordinal AS NUMERIC)) * 100 AS FLOAT64) / 100 / COUNT(CAST(ordinal AS NUMERIC)), ERROR('average_rounding_raise: BigQuery averages as DuckDB does only for fewer than 2,048 integers and a sum, scaled to a whole number for a DECIMAL, below 2^53')) AS r FROM input",
            expected_divergences: &["average_rounding_raise"],
        },
        ReliedTestCase {
            description: "avg of a DECIMAL under GROUP BY (), which DuckDB treats as no grouping, takes the whole-table path",
            query: "SELECT avg(CAST(ordinal AS DECIMAL(15,2))) AS r FROM input GROUP BY ()",
            expected_sql: "SELECT IF(IFNULL(ABS(SUM(CAST(ordinal AS NUMERIC))), 0) < 90071992547409.92, CAST(SUM(CAST(ordinal AS NUMERIC)) * 100 AS FLOAT64) / 100 / COUNT(CAST(ordinal AS NUMERIC)), ERROR('average_rounding_raise: BigQuery averages as DuckDB does only for fewer than 2,048 integers and a sum, scaled to a whole number for a DECIMAL, below 2^53')) AS r FROM input GROUP BY ()",
            expected_divergences: &["average_rounding_raise"],
        },
        ReliedTestCase {
            description: "avg of a DECIMAL as a grouped block's one aggregate, which DuckDB divides once in long double, below 82 values, 2,048 over 5 squared",
            query: "SELECT g, avg(CAST(ordinal AS DECIMAL(15,2))) AS r FROM input GROUP BY g",
            expected_sql: "SELECT g, IF(COUNT(CAST(ordinal AS NUMERIC)) < 82 AND IFNULL(ABS(SUM(CAST(ordinal AS NUMERIC))), 0) < 90071992547409.92, CAST(SUM(CAST(ordinal AS NUMERIC)) * 100 AS FLOAT64) / (COUNT(CAST(ordinal AS NUMERIC)) * 100), ERROR('average_rounding_raise: BigQuery averages as DuckDB does only for fewer than 2,048 integers and a sum, scaled to a whole number for a DECIMAL, below 2^53')) AS r FROM input GROUP BY g",
            expected_divergences: &["average_rounding_raise"],
        },
        ReliedTestCase {
            description: "avg of a DECIMAL with 2 places turns the scaled sum into a DOUBLE, then divides by 100 and by the count, as DuckDB does, at any count",
            query: "SELECT mean(CAST(ordinal AS DECIMAL(15,2))) AS r FROM input",
            expected_sql: "SELECT IF(IFNULL(ABS(SUM(CAST(ordinal AS NUMERIC))), 0) < 90071992547409.92, CAST(SUM(CAST(ordinal AS NUMERIC)) * 100 AS FLOAT64) / 100 / COUNT(CAST(ordinal AS NUMERIC)), ERROR('average_rounding_raise: BigQuery averages as DuckDB does only for fewer than 2,048 integers and a sum, scaled to a whole number for a DECIMAL, below 2^53')) AS r FROM input",
            expected_divergences: &["average_rounding_raise"],
        },
        ReliedTestCase {
            description: "sum of DISTINCT DOUBLEs sums where every value is a whole multiple of 2^-16 and their absolute sum stays below 2^37",
            query: "SELECT sum(DISTINCT d) AS r FROM input",
            expected_sql: "SELECT IF(COUNTIF(d * 65536 <> TRUNC(d * 65536)) = 0 AND IFNULL(SUM(ABS(d)), 0) < 137438953472, SUM(DISTINCT d), ERROR('float_sum_order: BigQuery sums these DOUBLE values as DuckDB does only where each is a whole multiple of 2^-16 and their absolute sum stays below 2^37')) AS r FROM input",
            expected_divergences: &["float_sum_order"],
        },
        ReliedTestCase {
            description: "regr_avgy with FILTER averages y as a DOUBLE over the kept rows where x is not NULL",
            query: "SELECT regr_avgy(x, ordinal) FILTER (WHERE g = 'a') AS r FROM input",
            expected_sql: "SELECT IF(COUNTIF(IF((g = 'a') AND ordinal IS NOT NULL, CAST(x AS FLOAT64), NULL) * 65536 <> TRUNC(IF((g = 'a') AND ordinal IS NOT NULL, CAST(x AS FLOAT64), NULL) * 65536)) = 0 AND IFNULL(SUM(ABS(IF((g = 'a') AND ordinal IS NOT NULL, CAST(x AS FLOAT64), NULL))), 0) < 137438953472, SUM(IF((g = 'a') AND ordinal IS NOT NULL, CAST(x AS FLOAT64), NULL)) / COUNT(IF((g = 'a') AND ordinal IS NOT NULL, CAST(x AS FLOAT64), NULL)), ERROR('float_sum_order: BigQuery sums these DOUBLE values as DuckDB does only where each is a whole multiple of 2^-16 and their absolute sum stays below 2^37')) AS r FROM input",
            expected_divergences: &["float_sum_order"],
        },
        ReliedTestCase {
            description: "decimal_average rounds the exact quotient half to even at the input's scale",
            query: "SELECT decimal_average(CAST(ordinal AS DECIMAL(18,3))) AS r FROM input",
            expected_sql: "SELECT CAST(ROUND(SUM(CAST(CAST(ordinal AS NUMERIC) AS BIGNUMERIC)) / COUNT(CAST(ordinal AS NUMERIC)), 3, 'ROUND_HALF_EVEN') AS NUMERIC) AS r FROM input",
            expected_divergences: &[],
        },
        ReliedTestCase {
            description: "weighted_avg divides the sum of products by the weights of rows whose value is not NULL",
            query: "SELECT weighted_avg(x, ordinal) AS r FROM input",
            expected_sql: "SELECT IEEE_DIVIDE(CAST(SUM(x * ordinal) AS FLOAT64), CAST(SUM(IF(x IS NOT NULL, ordinal, NULL)) AS FLOAT64)) AS r FROM input",
            expected_divergences: &["int64_raise"],
        },
        ReliedTestCase {
            description: "avg over a window writes the window after each aggregate of its guard",
            query: "SELECT avg(x) OVER (PARTITION BY g) AS r FROM input",
            expected_sql: "SELECT IF(COUNT(x) OVER (PARTITION BY g) < 2048 AND IFNULL(ABS(SUM(x) OVER (PARTITION BY g)), 0) < 9007199254740992, SUM(x) OVER (PARTITION BY g) / COUNT(x) OVER (PARTITION BY g), ERROR('average_rounding_raise: BigQuery averages as DuckDB does only for fewer than 2,048 integers and a sum, scaled to a whole number for a DECIMAL, below 2^53')) AS r FROM input",
            expected_divergences: &["average_rounding_raise", "int64_raise"],
        },
        ReliedTestCase {
            description: "arg_max and arg_min_null deciding by DOUBLEs rank NaN above every number, after NULLs for arg_min_null, as DuckDB does",
            query: "SELECT arg_max(x, d) AS a, arg_min_null(x, d) AS b FROM input",
            expected_sql: "SELECT IF(ARRAY_AGG(IF(d IS NULL, NULL, x) IGNORE NULLS ORDER BY IS_NAN(d) DESC, d DESC, x LIMIT 1)[SAFE_OFFSET(0)] IS DISTINCT FROM ARRAY_AGG(IF(d IS NULL, NULL, x) IGNORE NULLS ORDER BY IS_NAN(d) DESC, d DESC, x DESC LIMIT 1)[SAFE_OFFSET(0)], ERROR('DuckDB returns the value of any one of the rows tying on the value deciding arg_max or arg_min, and these rows hold several values'), ARRAY_AGG(IF(d IS NULL, NULL, x) IGNORE NULLS ORDER BY IS_NAN(d) DESC, d DESC, x LIMIT 1)[SAFE_OFFSET(0)]) AS a, IF(ARRAY_AGG(IF(d IS NULL, NULL, x) ORDER BY d IS NULL, IS_NAN(d), d, x LIMIT 1)[SAFE_OFFSET(0)] IS DISTINCT FROM ARRAY_AGG(IF(d IS NULL, NULL, x) ORDER BY d IS NULL, IS_NAN(d), d, x DESC LIMIT 1)[SAFE_OFFSET(0)], ERROR('DuckDB returns the value of any one of the rows tying on the value deciding arg_max or arg_min, and these rows hold several values'), ARRAY_AGG(IF(d IS NULL, NULL, x) ORDER BY d IS NULL, IS_NAN(d), d, x LIMIT 1)[SAFE_OFFSET(0)]) AS b FROM input",
            expected_divergences: &["arg_max_ties"],
        },
        ReliedTestCase {
            description: "arg_max_nulls_last with a count lists the top values, raising where breaking ties up or down lists different ones",
            query: "SELECT arg_max_nulls_last(x, g, 2) AS r FROM input",
            expected_sql: "SELECT IFNULL(IF(TO_JSON_STRING(ARRAY_AGG(x ORDER BY g DESC, x LIMIT 2)) <> TO_JSON_STRING(ARRAY_AGG(x ORDER BY g DESC, x DESC LIMIT 2)), ERROR('DuckDB returns the value of any one of the rows tying on the value deciding arg_max or arg_min, and these rows hold several values'), ARRAY_AGG(x ORDER BY g DESC, x LIMIT 2)), ERROR('BigQuery returns a NULL array as an empty one, so a NULL list cannot be returned')) AS r FROM input",
            expected_divergences: &["arg_max_ties", "null_element_raise", "null_list_raise"],
        },
        ReliedTestCase {
            description: "arg_min_nulls_last ranks a NULL deciding value after every other",
            query: "SELECT arg_min_nulls_last(ordinal, x) AS r FROM input",
            expected_sql: "SELECT IF(ARRAY_AGG(ordinal ORDER BY x IS NULL, x, ordinal LIMIT 1)[SAFE_OFFSET(0)] IS DISTINCT FROM ARRAY_AGG(ordinal ORDER BY x IS NULL, x, ordinal DESC LIMIT 1)[SAFE_OFFSET(0)], ERROR('DuckDB returns the value of any one of the rows tying on the value deciding arg_max or arg_min, and these rows hold several values'), ARRAY_AGG(ordinal ORDER BY x IS NULL, x, ordinal LIMIT 1)[SAFE_OFFSET(0)]) AS r FROM input",
            expected_divergences: &["arg_max_ties"],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted.sql,
            format!("{BIGQUERY_FIXTURE}{}", test_case.expected_sql),
            "{}",
            test_case.description
        );
        let relied: Vec<&str> = converted
            .provenance
            .divergences
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            relied, test_case.expected_divergences,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_deciding_value_spelled_two_ways_when_arg_max_is_converted_then_its_tie_guard_stays() {
    let test_cases = [
        ReliedTestCase {
            description: "one TIMESTAMP with and without its fraction ties",
            query: "CAST('2026-01-01 00:00:00' AS TIMESTAMP)|CAST('2026-01-01 00:00:00.000' AS TIMESTAMP)",
            expected_sql: "SELECT IF(ARRAY_AGG(ordinal IGNORE NULLS ORDER BY k DESC, ordinal LIMIT 1)[SAFE_OFFSET(0)] IS DISTINCT FROM ARRAY_AGG(ordinal IGNORE NULLS ORDER BY k DESC, ordinal DESC LIMIT 1)[SAFE_OFFSET(0)], ERROR('DuckDB returns the value of any one of the rows tying on the value deciding arg_max or arg_min, and these rows hold several values'), ARRAY_AGG(ordinal IGNORE NULLS ORDER BY k DESC, ordinal LIMIT 1)[SAFE_OFFSET(0)]) AS r FROM input",
            expected_divergences: &["arg_max_ties"],
        },
        ReliedTestCase {
            description: "a DOUBLE zero and minus zero tie",
            query: "CAST(0.0 AS DOUBLE)|CAST(-0.0 AS DOUBLE)",
            expected_sql: "SELECT IF(ARRAY_AGG(ordinal IGNORE NULLS ORDER BY IS_NAN(k) DESC, k DESC, ordinal LIMIT 1)[SAFE_OFFSET(0)] IS DISTINCT FROM ARRAY_AGG(ordinal IGNORE NULLS ORDER BY IS_NAN(k) DESC, k DESC, ordinal DESC LIMIT 1)[SAFE_OFFSET(0)], ERROR('DuckDB returns the value of any one of the rows tying on the value deciding arg_max or arg_min, and these rows hold several values'), ARRAY_AGG(ordinal IGNORE NULLS ORDER BY IS_NAN(k) DESC, k DESC, ordinal LIMIT 1)[SAFE_OFFSET(0)]) AS r FROM input",
            expected_divergences: &["arg_max_ties"],
        },
    ];
    for test_case in test_cases {
        let (first, second) = test_case
            .query
            .split_once('|')
            .expect(test_case.description);
        let converted = analyze(
            &format!(
                "WITH input AS (SELECT 1 AS ordinal, {first} AS k UNION ALL SELECT 2, {second}) SELECT arg_max(ordinal, k) AS r FROM input"
            ),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        assert!(
            converted.sql.ends_with(test_case.expected_sql),
            "{}: {}",
            test_case.description,
            converted.sql
        );
        let relied: Vec<&str> = converted
            .provenance
            .divergences
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            relied, test_case.expected_divergences,
            "{}",
            test_case.description
        );
    }
}
