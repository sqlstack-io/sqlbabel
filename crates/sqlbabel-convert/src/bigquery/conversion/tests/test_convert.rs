//! Converting BigQuery statements: what each rule writes and what it refuses.

use crate::bigquery::analysis::main::analyze::analyze;
use crate::bigquery::conversion::main::with_bigquery_options::with_bigquery_options;
use crate::bigquery::conversion::models::BigqueryOptions;
use crate::bigquery::conversion::tests::test_types::{
    ClockTestCase, ConvertTestCase, RefuseTestCase, ZoneRulesTestCase,
};

const FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, CAST(-7 AS INT64) AS x1, CAST(2.5 AS FLOAT64) AS f \
     UNION ALL SELECT 2, CAST(NULL AS INT64), CAST('NaN' AS FLOAT64)) ";
/// A time series for GAP_FILL: a DATETIME, a partition, and a FLOAT64 and a STRING to fill.
const SERIES_FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, CAST(DATETIME '2020-01-01 00:00:00' AS DATETIME) AS t, \
     CAST(1 AS INT64) AS p, CAST(2.5 AS FLOAT64) AS f, CAST('a' AS STRING) AS s \
     UNION ALL SELECT 2, DATETIME '2020-01-01 03:00:00', 1, 4.0, 'b') ";

#[test]
fn given_a_point_when_projecting_its_internal_text_then_conversion_refuses() {
    let test_cases = [
        RefuseTestCase {
            description: "a star cannot expose the point as VARCHAR",
            query: "SELECT * FROM input",
            expected_construct: "node:star",
            expected_reason: "use ST_ASTEXT",
        },
        RefuseTestCase {
            description: "a function cannot read a point as a string",
            query: "SELECT LENGTH(p) AS r FROM input",
            expected_construct: "node:expression",
            expected_reason: "use ST_ASTEXT",
        },
        RefuseTestCase {
            description: "longitude beyond the antimeridian needs wrapping",
            query: "SELECT ST_ASTEXT(ST_GEOGPOINT(181, 0)) AS r",
            expected_construct: "fn:ST_GEOGPOINT",
            expected_reason: "longitude",
        },
        RefuseTestCase {
            description: "a seventh decimal place cannot be silently rounded away",
            query: "SELECT ST_ASTEXT(ST_GEOGPOINT(1.0000001, 2)) AS r",
            expected_construct: "fn:ST_GEOGPOINT",
            expected_reason: "six decimal places",
        },
    ];
    for test_case in test_cases {
        let sql = format!(
            "WITH input AS (SELECT ST_GEOGPOINT(-122.35, 47.62) AS p) {}",
            test_case.query
        );
        let refusal = analyze(&sql).expect_err(test_case.description);
        assert_eq!(
            refusal
                .construct
                .map(|construct| construct.key())
                .as_deref(),
            Some(test_case.expected_construct),
            "{}",
            test_case.description
        );
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refusal.reason
        );
    }
}

#[test]
fn given_float_format_when_converting_then_only_the_opted_in_call_uses_printf() {
    let test_cases = [
        ConvertTestCase {
            description: "fixed and compact formats keep their precision",
            query: "SELECT FORMAT('%.2f|%g', f, f) AS r FROM input",
            expected_select: "printf('%.2f|%g', \"f\", \"f\")",
        },
        ConvertTestCase {
            description: "scientific notation keeps its sign flag and width",
            query: "SELECT FORMAT('%+9.3E', f) AS r FROM input",
            expected_select: "printf('%+9.3E', \"f\")",
        },
    ];
    let options = BigqueryOptions {
        float_format: true,
        ..BigqueryOptions::default()
    };
    for test_case in test_cases {
        let query = format!("{FIXTURE}{}", test_case.query);
        let result =
            with_bigquery_options(options, || analyze(&query)).expect(test_case.description);
        assert!(
            result.sql.contains(test_case.expected_select),
            "{}: {}",
            test_case.description,
            result.sql
        );
        assert!(
            result.provenance.divergences.contains_key("float_format"),
            "{}",
            test_case.description
        );
        assert!(analyze(&query).is_err(), "{}", test_case.description);
    }
}

#[test]
fn given_a_query_over_the_fixture_when_converted_then_duckdb_sql_computes_as_bigquery_does() {
    let test_cases = [
        ConvertTestCase {
            description: "the log analyzer folds ASCII without lowercasing Unicode",
            query: "SELECT TEXT_ANALYZE('ÉA%2526B') AS tokens FROM input",
            expected_select: "string_split_regex(translate(coalesce('ÉA%2526B', '')",
        },
        ConvertTestCase {
            description: "the named no-op analyzer preserves delimiters and case",
            query: "SELECT TEXT_ANALYZE('A,b', analyzer => 'NO_OP_ANALYZER') AS tokens FROM input",
            expected_select: "list_filter([CAST('A,b' AS VARCHAR)]",
        },
        ConvertTestCase {
            description: "only the chosen IF arm raises the query's message",
            query: "SELECT IF(x1 < 0, x1, ERROR('bad value')) AS r FROM input",
            expected_select: "ELSE CAST(error('raised by the query: ' || coalesce('bad value'",
        },
        ConvertTestCase {
            description: "the system time zone reads the pinned source session",
            query: "SELECT @@TIME_ZONE AS z FROM input",
            expected_select: "SELECT 'UTC' AS \"z\" FROM \"input\"",
        },
        ConvertTestCase {
            description: "COUNT(*) over a window that refines a named one keeps its OVER, the refined window written in full",
            query: "SELECT COUNT(*) OVER (w ROWS 1 PRECEDING) AS r FROM input WINDOW w AS (ORDER BY ordinal)",
            expected_select: "COUNT(*) OVER (ORDER BY \"ordinal\" NULLS FIRST ROWS 1 PRECEDING) AS \"r\"",
        },
        ConvertTestCase {
            description: "a FULL JOIN USING column reads either side's value, and qualified columns keep their relation",
            query: "SELECT x1, a.ordinal AS l FROM input AS a FULL JOIN input AS b USING (x1)",
            expected_select: "SELECT COALESCE(\"a\".\"x1\", \"b\".\"x1\") AS \"x1\", \"a\".\"ordinal\" AS \"l\" FROM \"input\" AS \"a\" FULL JOIN \"input\" AS \"b\" ON (\"a\".\"x1\" = \"b\".\"x1\")",
        },
        ConvertTestCase {
            description: "UNNEST WITH OFFSET numbers the elements from 0",
            query: "SELECT v, o FROM UNNEST(['a', 'b']) AS v WITH OFFSET AS o",
            expected_select: "SELECT \"v\" AS \"v\", \"o\" AS \"o\" FROM (SELECT unnest(CAST(['a', 'b'] AS VARCHAR[])) AS \"v\", unnest(range(len(CAST(['a', 'b'] AS VARCHAR[])))) AS \"o\")",
        },
        ConvertTestCase {
            description: "SELECT * EXCEPT and REPLACE keep the columns' order, replacing in place",
            query: "SELECT * EXCEPT (f) REPLACE (x1 * 10 AS x1) FROM input",
            expected_select: "SELECT \"ordinal\" AS \"ordinal\", (\"x1\" * 10) AS \"x1\" FROM \"input\"",
        },
        ConvertTestCase {
            description: "a scalar subquery that may return several rows raises as BigQuery does, one of a single aggregate needs no guard",
            query: "SELECT (SELECT x1 FROM input) AS r, (SELECT MAX(x1) FROM input) AS m",
            expected_select: "SELECT (SELECT CASE WHEN count(*) > 1 THEN error('argument rejected: Scalar subquery produced more than one element') ELSE any_value(\"x1\") END FROM (SELECT \"x1\" AS \"x1\" FROM \"input\")) AS \"r\", (SELECT MAX(\"x1\") AS \"f0_\" FROM \"input\") AS \"m\"",
        },
        ConvertTestCase {
            description: "a correlated subquery reads a name its own relation lacks from the row around it, qualified so DuckDB cannot read it from the subquery's",
            query: "SELECT EXISTS(SELECT 1 FROM UNNEST([1, 2]) AS v WHERE v = x1) AS r FROM input",
            expected_select: "WHERE (\"v\" = \"input\".\"x1\")) AS \"r\" FROM \"input\"",
        },
        ConvertTestCase {
            description: "IN UNNEST reads the array's elements as a subquery's rows, and NOT IN negates the test",
            query: "SELECT x1 NOT IN UNNEST([1, -7]) AS r FROM input",
            expected_select: "SELECT (NOT (\"x1\" IN (SELECT unnest(CAST([1, -7] AS BIGINT[]))))) AS \"r\"",
        },
        ConvertTestCase {
            description: "a pipe's ORDER BY, LIMIT and SELECT fold into one block, since SQL projects rows the same before ordering them",
            query: "FROM input |> ORDER BY ordinal DESC |> LIMIT 1 |> SELECT x1",
            expected_select: "SELECT \"x1\" AS \"x1\" FROM \"input\" ORDER BY \"ordinal\" DESC NULLS LAST LIMIT 1",
        },
        ConvertTestCase {
            description: "pipe AGGREGATE puts its grouping keys before its aggregates and GROUP AND ORDER BY orders by them",
            query: "FROM input |> AGGREGATE COUNT(*) AS n GROUP AND ORDER BY x1 DESC",
            expected_select: "SELECT \"x1\" AS \"x1\", COUNT(*) AS \"n\" FROM \"input\" GROUP BY 1 ORDER BY \"x1\" DESC",
        },
        ConvertTestCase {
            description: "a WHERE after SET reads the column SET wrote, so the SET block becomes a subquery",
            query: "FROM input |> SET x1 = x1 + 1 |> WHERE x1 > 0",
            expected_select: "FROM (SELECT \"ordinal\" AS \"ordinal\", (\"x1\" + 1) AS \"x1\", \"f\" AS \"f\" FROM \"input\") WHERE (\"x1\" > 0)",
        },
        ConvertTestCase {
            description: "EXCEPT DISTINCT combines two queries of the same column types",
            query: "SELECT x1 FROM input EXCEPT DISTINCT SELECT ordinal FROM input",
            expected_select: "(SELECT \"x1\" AS \"x1\" FROM \"input\") EXCEPT (SELECT \"ordinal\" AS \"ordinal\" FROM \"input\")",
        },
        ConvertTestCase {
            description: "UNION ALL BY NAME compares types by name even in reverse order",
            query: "SELECT x1, f FROM input UNION ALL BY NAME SELECT f, x1 FROM input",
            expected_select: "(SELECT \"x1\" AS \"x1\", \"f\" AS \"f\" FROM \"input\") UNION ALL BY NAME (SELECT \"f\" AS \"f\", \"x1\" AS \"x1\" FROM \"input\")",
        },
        ConvertTestCase {
            description: "GENERATE_ARRAY raises for a step of 0 only when its bounds are not NULL, as BigQuery checks them first",
            query: "SELECT GENERATE_ARRAY(1, x1, x1) AS r FROM input",
            expected_select: "WHEN \"x1\" IS NOT NULL AND \"x1\" = 0 THEN error('argument rejected: GENERATE_ARRAY step cannot be 0') ELSE generate_series(1, \"x1\", \"x1\") END)",
        },
        ConvertTestCase {
            description: "ARRAY_SLICE's 0-based offsets become 1-based positions, a negative offset counting from the end in both",
            query: "SELECT ARRAY_LENGTH(ARRAY_SLICE([1, 2, 3], 1, -1)) AS r FROM input",
            expected_select: "len(list_slice(CAST([1, 2, 3] AS BIGINT[]), 2, -1)) AS \"r\"",
        },
        ConvertTestCase {
            description: "ARRAY_AGG with IGNORE NULLS, ORDER BY and LIMIT filters, orders, then keeps the first rows",
            query: "SELECT ARRAY_LENGTH(ARRAY_AGG(x1 IGNORE NULLS ORDER BY ordinal DESC LIMIT 2)) AS r FROM input",
            expected_select: "ELSE (list(\"x1\" ORDER BY \"ordinal\" DESC NULLS LAST) FILTER (WHERE \"x1\" IS NOT NULL))[1:2] END) AS \"r\"",
        },
        ConvertTestCase {
            description: "an array literal takes its elements' supertype, and the length of a known array folds",
            query: "SELECT [1, 2.5] AS r, ARRAY_LENGTH([1, 2]) AS n FROM input",
            expected_select: "SELECT CAST([1, CAST(2.5 AS DOUBLE)] AS DOUBLE[]) AS \"r\", CAST(2 AS BIGINT) AS \"n\"",
        },
        ConvertTestCase {
            description: "OFFSET counts from 0 and ORDINAL from 1, each raising past the end as BigQuery does",
            query: "SELECT [x1, 2][OFFSET(1)] AS r, [x1, 2][SAFE_ORDINAL(1)] AS s FROM input",
            expected_select: "SELECT (CASE WHEN len(CAST([\"x1\", 2] AS BIGINT[])) < 2 THEN error('argument rejected: Array index is out of bounds (overflow)') ELSE CAST([\"x1\", 2] AS BIGINT[])[2] END) AS \"r\", CAST([\"x1\", 2] AS BIGINT[])[1] AS \"s\"",
        },
        ConvertTestCase {
            description: "a result array is written as BigQuery writes it: NULL as empty, and an error for a NULL element",
            query: "SELECT [x1] AS r FROM input",
            expected_select: "SELECT (CASE WHEN list_count(CAST([\"x1\"] AS BIGINT[])) < len(CAST([\"x1\"] AS BIGINT[])) THEN error('argument rejected: Array cannot have a null element') ELSE coalesce(CAST([\"x1\"] AS BIGINT[]), []) END) AS \"r\"",
        },
        ConvertTestCase {
            description: "ARRAY_TO_STRING writes its NULL text in place of each NULL element, which DuckDB's skips",
            query: "SELECT ARRAY_TO_STRING(['a', NULL], ',', 'N') AS r FROM input",
            expected_select: "array_to_string(list_transform(CAST(['a', NULL] AS VARCHAR[]), lambda e: coalesce(e, 'N')), ',') AS \"r\"",
        },
        ConvertTestCase {
            description: "RANK over a partitioned, ordered window keeps the window as written",
            query: "SELECT x1, RANK() OVER (PARTITION BY x1 ORDER BY ordinal DESC) AS r FROM input",
            expected_select: "rank() OVER (PARTITION BY \"x1\" ORDER BY \"ordinal\" DESC NULLS LAST) AS \"r\"",
        },
        ConvertTestCase {
            description: "a named window stays named, its WINDOW clause written before QUALIFY",
            query: "SELECT LAG(x1, 2, 0) OVER w AS r FROM input WINDOW w AS (ORDER BY ordinal) QUALIFY r > 0",
            expected_select: "lag(\"x1\", 2, 0) OVER \"w\" AS \"r\" FROM \"input\" WINDOW \"w\" AS (ORDER BY \"ordinal\" NULLS FIRST) QUALIFY",
        },
        ConvertTestCase {
            description: "an aggregate over a ROWS frame takes the OVER after its FILTER",
            query: "SELECT COUNTIF(x1 > 0) OVER (ORDER BY ordinal ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS r FROM input",
            expected_select: "COUNT(*) FILTER (WHERE (\"x1\" > 0)) OVER (ORDER BY \"ordinal\" NULLS FIRST ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS \"r\"",
        },
        ConvertTestCase {
            description: "INT64 SUM raises when the positive or the negative values alone leave INT64, as BigQuery's sum in input order may",
            query: "SELECT SUM(x1) AS r FROM input",
            expected_select: "SELECT CAST((CASE WHEN sum(\"x1\") FILTER (WHERE \"x1\" > 0) > 9223372036854775807 OR sum(\"x1\") FILTER (WHERE \"x1\" < 0) < -9223372036854775808 THEN error('Overflow: int64 overflow') ELSE sum(\"x1\") END) AS BIGINT) AS \"r\"",
        },
        ConvertTestCase {
            description: "COUNTIF counts with a filter, which gives 0 over no rows as BigQuery does, not count_if's NULL",
            query: "SELECT COUNTIF(x1 > 0) AS r, COUNT(DISTINCT x1) AS d, COUNT(*) AS n FROM input",
            expected_select: "SELECT COUNT(*) FILTER (WHERE (\"x1\" > 0)) AS \"r\", COUNT(DISTINCT \"x1\") AS \"d\", COUNT(*) AS \"n\"",
        },
        ConvertTestCase {
            description: "a FLOAT64 key sorts NaN after NULL and before every number, as BigQuery does",
            query: "SELECT ARRAY_AGG(f ORDER BY f DESC) AS r FROM input",
            expected_select: "list(\"f\" ORDER BY NOT isnan(\"f\") DESC NULLS LAST, \"f\" DESC NULLS LAST)",
        },
        ConvertTestCase {
            description: "MIN of FLOAT64 is NaN for a NaN input, as DuckDB's max is",
            query: "SELECT MIN(f) AS r FROM input",
            expected_select: "SELECT (-max(-\"f\")) AS \"r\"",
        },
        ConvertTestCase {
            description: "MAX_BY skips a NULL key and prefers a non-NULL value among the tied rows",
            query: "SELECT MAX_BY(x1, ordinal) AS r, ANY_VALUE(x1 HAVING MIN ordinal) AS s FROM input",
            expected_select: "SELECT arg_max_null(\"x1\", (\"ordinal\", \"x1\" IS NOT NULL)) FILTER (WHERE \"ordinal\" IS NOT NULL) AS \"r\", arg_min_null(\"x1\", (\"ordinal\", \"x1\" IS NULL)) FILTER (WHERE \"ordinal\" IS NOT NULL) AS \"s\"",
        },
        ConvertTestCase {
            description: "STRING_AGG with LIMIT keeps that many non-NULL values; of BYTES it joins them with BYTES",
            query: "SELECT STRING_AGG(CAST(x1 AS STRING), '-' ORDER BY ordinal LIMIT 1) AS r, STRING_AGG(CAST(CAST(x1 AS STRING) AS BYTES) ORDER BY ordinal) AS b FROM input",
            expected_select: "ELSE array_to_string((list(CAST(\"x1\" AS VARCHAR) ORDER BY \"ordinal\" NULLS FIRST) FILTER (WHERE CAST(\"x1\" AS VARCHAR) IS NOT NULL))[1:1], '-') END AS \"r\"",
        },
        ConvertTestCase {
            description: "RANGE_BUCKET counts the elements at most the point; a known sorted array needs no check",
            query: "SELECT RANGE_BUCKET(x1, [0, 10]) AS r FROM input",
            expected_select: "SELECT (CASE WHEN \"x1\" IS NULL THEN NULL ELSE len(list_filter(CAST([0, 10] AS BIGINT[]), lambda e: e <= \"x1\")) END) AS \"r\"",
        },
        ConvertTestCase {
            description: "GENERATE_DATE_ARRAY steps months from the day each element reached, as DuckDB's series does",
            query: "SELECT GENERATE_DATE_ARRAY(DATE '2016-01-31', DATE '2016-05-31', INTERVAL 1 MONTH) AS r FROM input",
            expected_select: "list_transform(generate_series(DATE '2016-01-31', DATE '2016-05-31', INTERVAL '1' MONTH), lambda d: CAST(d AS DATE))",
        },
        ConvertTestCase {
            description: "ARRAY_TO_STRING by a delimiter read from a column writes it before each element and cuts the first",
            query: "SELECT ARRAY_TO_STRING(['a', NULL, 'b'], CAST(x1 AS STRING)) AS r FROM input",
            expected_select: "substr(array_to_string(list_transform(",
        },
        ConvertTestCase {
            description: "STRING_AGG keeps its ORDER BY and writes BigQuery's default delimiter",
            query: "SELECT STRING_AGG(CAST(x1 AS STRING) ORDER BY ordinal DESC) AS r FROM input",
            expected_select: "string_agg(CAST(\"x1\" AS VARCHAR), ',' ORDER BY \"ordinal\" DESC NULLS LAST) END AS \"r\"",
        },
        ConvertTestCase {
            description: "GROUP BY a select alias that shadows a column groups by the alias, as BigQuery reads the name",
            query: "SELECT ordinal AS x1 FROM input GROUP BY x1",
            expected_select: "SELECT \"ordinal\" AS \"x1\" FROM \"input\" GROUP BY 1",
        },
        ConvertTestCase {
            description: "GROUP BY ALL keys the items that read a column, not a constant",
            query: "SELECT 'k' AS k, x1 + 1 AS a FROM input GROUP BY ALL",
            expected_select: "FROM \"input\" GROUP BY 2",
        },
        ConvertTestCase {
            description: "GROUPING SETS of select items and the empty set keep their shape, each item by ordinal",
            query: "SELECT x1, ordinal FROM input GROUP BY GROUPING SETS((x1), (ordinal), ())",
            expected_select: "GROUP BY GROUPING SETS((1), (2), ())",
        },
        ConvertTestCase {
            description: "ROLLUP of an ordinal and a column",
            query: "SELECT x1, ordinal FROM input GROUP BY ROLLUP(2, x1)",
            expected_select: "GROUP BY ROLLUP(2, 1)",
        },
        ConvertTestCase {
            description: "GROUP BY an expression of columns that no item names",
            query: "SELECT x1 + 1 AS a FROM input GROUP BY x1 + 1",
            expected_select: "SELECT (\"x1\" + 1) AS \"a\" FROM \"input\" GROUP BY (\"x1\" + 1)",
        },
        ConvertTestCase {
            description: "HAVING reads a select alias as its expression",
            query: "SELECT x1 AS k FROM input GROUP BY k HAVING k > 0",
            expected_select: "SELECT \"x1\" AS \"k\" FROM \"input\" GROUP BY 1 HAVING (\"x1\" > 0)",
        },
        ConvertTestCase {
            description: "DISTINCT, NULLS FIRST on a descending key, LIMIT and OFFSET",
            query: "SELECT DISTINCT x1 FROM input ORDER BY x1 DESC NULLS FIRST LIMIT 2 OFFSET 1",
            expected_select: "SELECT DISTINCT \"x1\" AS \"x1\" FROM \"input\" ORDER BY \"x1\" DESC NULLS FIRST LIMIT 2 OFFSET 1",
        },
        ConvertTestCase {
            description: "the fixture becomes VALUES typed by its first row, and the query reads it",
            query: "SELECT x1 AS r FROM input ORDER BY ordinal",
            expected_select: "WITH \"input\"(\"ordinal\", \"x1\", \"f\") AS (VALUES (CAST(1 AS BIGINT), CAST(-7 AS BIGINT), CAST(2.5 AS DOUBLE)), (2, CAST(NULL AS BIGINT), CAST('NaN' AS DOUBLE))) SELECT \"x1\" AS \"r\" FROM \"input\" ORDER BY \"ordinal\"",
        },
        ConvertTestCase {
            description: "a DATE literal with one-digit month and day is written zero-padded",
            query: "SELECT DATE '2000-2-9' AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT DATE '2000-02-09' AS \"r\"",
        },
        ConvertTestCase {
            description: "a TIMESTAMP literal without a zone is read in UTC, not the session's zone",
            query: "SELECT TIMESTAMP '2016-07-30 12:34:56' AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT TIMESTAMPTZ '2016-07-30 12:34:56+00:00' AS \"r\"",
        },
        ConvertTestCase {
            description: "a TIMESTAMP literal's one-digit offset keeps its sign and becomes hours and minutes",
            query: "SELECT TIMESTAMP '2000-02-29 00:00:00-8' AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT TIMESTAMPTZ '2000-02-29 00:00:00-08:00' AS \"r\"",
        },
        ConvertTestCase {
            description: "an interval whose months and days differ in sign raises when the months alone pass year 9999",
            query: "SELECT DATETIME '9999-12-31 00:00:00' + INTERVAL '0-1 -40' YEAR TO DAY AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT (CASE WHEN NOT ((TIMESTAMP '9999-12-31 00:00:00' + to_months(1)) BETWEEN TIMESTAMP '0001-01-01 00:00:00' AND TIMESTAMP '9999-12-31 23:59:59.999999') OR NOT (((TIMESTAMP '9999-12-31 00:00:00' + to_months(1)) + to_days(-40)) BETWEEN TIMESTAMP '0001-01-01 00:00:00' AND TIMESTAMP '9999-12-31 23:59:59.999999') THEN error('Overflow: date or time value out of BigQuery''s range') ELSE (CASE WHEN NOT ((TIMESTAMP '9999-12-31 00:00:00' + INTERVAL '1 months -40 days') BETWEEN TIMESTAMP '0001-01-01 00:00:00' AND TIMESTAMP '9999-12-31 23:59:59.999999') THEN error('Overflow: date or time value out of BigQuery''s range') ELSE (TIMESTAMP '9999-12-31 00:00:00' + INTERVAL '1 months -40 days') END) END) AS \"r\"",
        },
        ConvertTestCase {
            description: "an empty array needs no sort and preserves its column type",
            query: "SELECT ARRAY(SELECT x1 FROM input WHERE FALSE) AS r",
            expected_select: "ARRAY(SELECT \"x1\" AS \"x1\" FROM \"input\" WHERE FALSE)",
        },
        ConvertTestCase {
            description: "an ordered array of rows restores field names only at the result boundary",
            query: "SELECT ARRAY(SELECT AS STRUCT x1 AS n, ordinal FROM input WHERE x1 IS NULL ORDER BY ordinal) AS r",
            expected_select: "struct_pack(\"n\" := struct_extract(s, 'f1'), \"ordinal\" := struct_extract(s, 'f2'))",
        },
        ConvertTestCase {
            description: "a scalar row reads its named field by position",
            query: "SELECT (SELECT AS STRUCT 1 AS a, 'b' AS b).b AS r",
            expected_select: "struct_extract((SELECT struct_pack(f1 := \"a\", f2 := \"b\") AS packed",
        },
        ConvertTestCase {
            description: "casting a duration keeps calendar fields separate from elapsed microseconds",
            query: "SELECT CAST('P1M-2DT-0.5S' AS INTERVAL) AS r",
            expected_select: "to_months(v['months']::INT) + to_days(v['days']::INT) + to_microseconds(v['micros']::BIGINT)",
        },
        ConvertTestCase {
            description: "YEAR TO SECOND keeps months, days and time apart, each section signed on its own",
            query: "SELECT INTERVAL '1-2 -3 4:5:6.7' YEAR TO SECOND AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT INTERVAL '14 months -3 days 04:05:06.7' AS \"r\"",
        },
        ConvertTestCase {
            description: "a negative count of quarters folds to months",
            query: "SELECT INTERVAL -3 QUARTER AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT INTERVAL '-9 months' AS \"r\"",
        },
        ConvertTestCase {
            description: "an interval of a column's days raises past BigQuery's field limit",
            query: "SELECT INTERVAL x1 DAY AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT (CASE WHEN NOT (\"x1\" BETWEEN -3660000 AND 3660000) THEN error('argument rejected: Interval field is out of range; error in INTERVAL expression') ELSE to_days(\"x1\") END) AS \"r\"",
        },
        ConvertTestCase {
            description: "RANGE_CONTAINS of a range literal is two comparisons with its bounds, the end excluded",
            query: "SELECT RANGE_CONTAINS(RANGE<DATE> '[2020-01-01, 2020-02-01)', DATE '2020-02-01') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT (DATE '2020-01-01' <= DATE '2020-02-01' AND DATE '2020-02-01' < DATE '2020-02-01') AS \"r\"",
        },
        ConvertTestCase {
            description: "RANGE_CONTAINS of an UNBOUNDED start tests only the end",
            query: "SELECT RANGE_CONTAINS(RANGE<DATE> '[UNBOUNDED, 2020-02-01)', DATE '2020-01-31') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT (DATE '2020-01-31' < DATE '2020-02-01') AS \"r\"",
        },
        ConvertTestCase {
            description: "a range with an UNBOUNDED start is not within one that starts at a date",
            query: "SELECT RANGE_CONTAINS(RANGE<DATE> '[2020-01-01, 2020-02-01)', RANGE<DATE> '[UNBOUNDED, 2020-01-15)') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT (FALSE) AS \"r\"",
        },
        ConvertTestCase {
            description: "a range with an UNBOUNDED start is within another with an UNBOUNDED start",
            query: "SELECT RANGE_CONTAINS(RANGE<DATE> '[UNBOUNDED, 2020-02-01)', RANGE<DATE> '[UNBOUNDED, 2020-01-15)') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT (DATE '2020-01-15' <= DATE '2020-02-01') AS \"r\"",
        },
        ConvertTestCase {
            description: "a RANGE result is the struct of its bounds, an UNBOUNDED one NULL",
            query: "SELECT RANGE<DATE> '[2020-01-01, UNBOUNDED)' AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT {'lo': DATE '2020-01-01', 'hi': CAST(NULL AS DATE)} AS \"r\"",
        },
        ConvertTestCase {
            description: "SAFE_CAST of a reversed range returns a NULL struct",
            query: "SELECT SAFE_CAST('[2020-02-01, 2020-01-01)' AS RANGE<DATE>) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST(NULL AS STRUCT(lo DATE, hi DATE)) AS \"r\"",
        },
        ConvertTestCase {
            description: "SAFE_CAST rejects a second space before the upper bound",
            query: "SELECT SAFE_CAST('[2020-01-01,  2020-02-01)' AS RANGE<DATE>) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST(NULL AS STRUCT(lo DATE, hi DATE)) AS \"r\"",
        },
        ConvertTestCase {
            description: "RANGE of a column raises where its start is not before its end",
            query: "SELECT RANGE(DATE_FROM_UNIX_DATE(x1), DATE '2020-01-01') AS r FROM input ORDER BY ordinal",
            expected_select: ">= DATE '2020-01-01' THEN error('argument rejected: Range start element must be smaller than range end element')",
        },
        ConvertTestCase {
            description: "RANGE_INTERSECT of two literals folds to their overlap",
            query: "SELECT RANGE_INTERSECT(RANGE<DATE> '[2020-01-01, 2020-03-01)', RANGE<DATE> '[2020-02-01, UNBOUNDED)') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT {'lo': DATE '2020-02-01', 'hi': DATE '2020-03-01'} AS \"r\"",
        },
        ConvertTestCase {
            description: "RANGE_INTERSECT of two literals that only meet folds to BigQuery's error",
            query: "SELECT RANGE_INTERSECT(RANGE<DATE> '[2020-01-01, 2020-02-01)', RANGE<DATE> '[2020-02-01, UNBOUNDED)') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST(error('argument rejected: Provided RANGE inputs do not overlap') AS STRUCT(lo DATE, hi DATE)) AS \"r\"",
        },
        ConvertTestCase {
            description: "SAFE.RANGE_INTERSECT of two literals that only meet folds to NULL",
            query: "SELECT SAFE.RANGE_INTERSECT(RANGE<DATE> '[2020-01-01, 2020-02-01)', RANGE<DATE> '[2020-02-01, UNBOUNDED)') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST(NULL AS STRUCT(lo DATE, hi DATE)) AS \"r\"",
        },
        ConvertTestCase {
            description: "GENERATE_RANGE_ARRAY of a literal a few years long needs no length check",
            query: "SELECT GENERATE_RANGE_ARRAY(RANGE<DATE> '[2020-01-31, 2020-05-01)', INTERVAL 1 MONTH) AS r FROM input ORDER BY ordinal",
            expected_select: "WHEN list_count(list_transform(list_filter(range(0, date_diff('month', DATE '2020-01-31', DATE '2020-05-01') // 1 + 2)",
        },
        ConvertTestCase {
            description: "GENERATE_RANGE_ARRAY of a literal spanning millennia by day keeps the length check",
            query: "SELECT GENERATE_RANGE_ARRAY(RANGE<DATE> '[0001-01-01, 9999-01-01)', INTERVAL 1 DAY) AS r FROM input ORDER BY ordinal",
            expected_select: "WHEN date_diff('day', DATE '0001-01-01', DATE '9999-01-01') // 1 >= 100000 THEN",
        },
        ConvertTestCase {
            description: "a comma join of an UNNEST reads the row beside it",
            query: "SELECT ordinal, v FROM input, UNNEST([x1, ordinal]) AS v ORDER BY ordinal, v",
            expected_select: "FROM \"input\" AS \"input\", (SELECT unnest(CAST([\"input\".\"x1\", \"input\".\"ordinal\"] AS BIGINT[])) AS \"v\") AS \"v\"",
        },
        ConvertTestCase {
            description: "RANGE_SESSIONIZE by default joins ranges that meet, each starting a session only past every earlier end",
            query: ", t AS (SELECT ordinal AS k, RANGE(DATE '2020-01-01', DATE '2020-02-01') AS r FROM input) SELECT k, RANGE_START(session_range) AS s FROM RANGE_SESSIONIZE(TABLE t, 'r', ['k']) ORDER BY k",
            expected_select: "count(*) FILTER (WHERE NOT \"lo#\" <= \"reach#\") OVER (PARTITION BY \"k\" ORDER BY \"lo#\" NULLS FIRST, \"hi#\" NULLS FIRST ROWS UNBOUNDED PRECEDING)",
        },
        ConvertTestCase {
            description: "RANGE_SESSIONIZE raises on every row of a partition holding an unbounded range, so a filter cannot skip the raise",
            query: ", t AS (SELECT ordinal AS k, RANGE(DATE '2020-01-01', DATE '2020-02-01') AS r FROM input) SELECT k FROM RANGE_SESSIONIZE(TABLE t, 'r', ['k']) ORDER BY k",
            expected_select: "CASE WHEN bool_or(\"lo#\" IS NULL OR \"hi#\" IS NULL) OVER (PARTITION BY \"k\") THEN error(",
        },
        ConvertTestCase {
            description: "RANGE_INTERSECT of DATETIME literals ending and starting at one instant written with different fractions folds to BigQuery's error",
            query: "SELECT RANGE_INTERSECT(RANGE<DATETIME> '[2020-01-01 00:00:00, 2020-01-01 12:00:00.0)', RANGE<DATETIME> '[2020-01-01 12:00:00, 2020-01-02 00:00:00)') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST(error('argument rejected: Provided RANGE inputs do not overlap') AS STRUCT(lo TIMESTAMP, hi TIMESTAMP)) AS \"r\"",
        },
        ConvertTestCase {
            description: "RANGE of DATETIME literals naming one instant with different fractions folds to BigQuery's error",
            query: "SELECT RANGE(DATETIME '2020-01-01 00:00:00', DATETIME '2020-01-01 00:00:00.0') AS r FROM input ORDER BY ordinal",
            expected_select: "error('argument rejected: Range start element must be smaller than range end element')",
        },
        ConvertTestCase {
            description: "RANGE_SESSIONIZE with OVERLAPS keeps ranges that only meet apart",
            query: ", t AS (SELECT ordinal AS k, RANGE(DATE '2020-01-01', DATE '2020-02-01') AS r FROM input) SELECT k FROM RANGE_SESSIONIZE(TABLE t, 'r', ['k'], 'OVERLAPS') ORDER BY k",
            expected_select: "FILTER (WHERE NOT \"lo#\" < \"reach#\")",
        },
        ConvertTestCase {
            description: "CAST FORMAT reads a delimited year of 1 to 4 digits, a delimited one-digit month and leading spaces, as BigQuery was recorded reading them",
            query: "SELECT CAST(CAST(x1 AS STRING) AS DATE FORMAT 'YYYY-MM-DD') AS r FROM input ORDER BY ordinal",
            expected_select: "' *(?:0{0,3}[1-9]|0{0,2}[1-9][0-9]|0?[1-9][0-9]{2}|[1-9][0-9]{3})\\-(?:0?[1-9]|1[0-2])\\-(?:0[1-9]|[12][0-9]|3[01])'",
        },
        ConvertTestCase {
            description: "CAST FORMAT reads an undelimited year and month in their full digits",
            query: "SELECT CAST(CAST(x1 AS STRING) AS DATE FORMAT 'YYYYMMDD') AS r FROM input ORDER BY ordinal",
            expected_select: "' *(?:000[1-9]|00[1-9][0-9]|0[1-9][0-9]{2}|[1-9][0-9]{3})(?:0[1-9]|1[0-2])(?:0[1-9]|[12][0-9]|3[01])'",
        },
        ConvertTestCase {
            description: "RANGE_START of a literal with an UNBOUNDED start is a NULL date",
            query: "SELECT RANGE_START(RANGE<DATE> '[UNBOUNDED, 2020-02-01)') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST(NULL AS DATE) AS \"r\"",
        },
        ConvertTestCase {
            description: "a DATETIME literal cast to STRING pads its fraction to whole milliseconds",
            query: "SELECT CAST(DATETIME '2016-07-30 12:34:56.1' AS STRING) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT '2016-07-30 12:34:56.100' AS \"r\"",
        },
        ConvertTestCase {
            description: "a TIMESTAMP cast to DATE takes the day in UTC, whatever DuckDB's session zone",
            query: "SELECT CAST(TIMESTAMP '2016-07-30 23:30:00-08' AS DATE) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST(timezone('UTC', TIMESTAMPTZ '2016-07-30 23:30:00-08:00') AS DATE) AS \"r\"",
        },
        ConvertTestCase {
            description: "^ is XOR, which DuckDB spells xor",
            query: "SELECT x1 ^ 3 AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT xor(\"x1\", 3) AS \"r\"",
        },
        ConvertTestCase {
            description: "a hexadecimal literal folds to its value",
            query: "SELECT 0x1F AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST(31 AS BIGINT) AS \"r\"",
        },
        ConvertTestCase {
            description: ">> by a literal shifts the 64-bit word, filling with zeros",
            query: "SELECT x1 >> 1 AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT ((\"x1\" >> 1) & 9223372036854775807) AS \"r\"",
        },
        ConvertTestCase {
            description: "GREATEST is NULL when any argument is NULL",
            query: "SELECT GREATEST(x1, 2) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT (CASE WHEN \"x1\" IS NULL THEN NULL ELSE greatest(\"x1\", CAST(2 AS BIGINT)) END) AS \"r\"",
        },
        ConvertTestCase {
            description: "a FLOAT64 equality reads NaN as equal to nothing",
            query: "SELECT f = f AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT (CASE WHEN isnan(\"f\") THEN FALSE ELSE (\"f\" = \"f\") END) AS \"r\"",
        },
        ConvertTestCase {
            description: "a FLOAT64 literal cast to STRING folds to %.15g where that reads back",
            query: "SELECT CAST(1e-5 AS STRING) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT '1e-05' AS \"r\"",
        },
        ConvertTestCase {
            description: "a FLOAT64 literal %.15g cannot hold folds to %.17g, not the shortest form",
            query: "SELECT CAST(0.6666666666666666 AS STRING) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT '0.66666666666666663' AS \"r\"",
        },
        ConvertTestCase {
            description: "a FLOAT64 column cast to STRING writes %.15g or %.17g, and nan for any NaN",
            query: "SELECT CAST(f AS STRING) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT (CASE WHEN isnan(\"f\") THEN 'nan' WHEN CAST(printf('%.15g', \"f\") AS DOUBLE) = \"f\" THEN printf('%.15g', \"f\") ELSE printf('%.17g', \"f\") END) AS \"r\"",
        },
        ConvertTestCase {
            description: "~ of a BYTES literal folds byte by byte",
            query: "SELECT ~b'abc' AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST('\\x9E\\x9D\\x9C' AS BLOB) AS \"r\"",
        },
        ConvertTestCase {
            description: "a BYTES shift by a column shifts DuckDB BIT, keeping empty BYTES empty",
            query: "SELECT b'abc' << x1 AS r FROM input ORDER BY ordinal",
            expected_select: "CAST((CAST(CAST('abc' AS BLOB) AS BIT) << CAST(least(\"x1\", 2147483647) AS INTEGER)) AS BLOB)",
        },
        ConvertTestCase {
            description: "LEFT by a column slices, which keeps a NULL count NULL",
            query: "SELECT LEFT('abc', x1) AS r FROM input ORDER BY ordinal",
            expected_select: "ELSE 'abc'[:\"x1\"] END",
        },
        ConvertTestCase {
            description: "RIGHT by a column slices from the end, so a count of 0 stays empty",
            query: "SELECT RIGHT('abc', x1) AS r FROM input ORDER BY ordinal",
            expected_select: "'abc'[-\"x1\":][:\"x1\"]",
        },
        ConvertTestCase {
            description: "LEFT by a small literal stays DuckDB's left",
            query: "SELECT LEFT('abc', 2) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT left('abc', 2) AS \"r\"",
        },
        ConvertTestCase {
            description: "SUBSTR slices, where a negative start counts from the end as in BigQuery",
            query: "SELECT SUBSTR('abc', x1, 2) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT 'abc'[\"x1\":][:2] AS \"r\"",
        },
        ConvertTestCase {
            description: "UNICODE of a literal folds to its first code point, 0 when empty",
            query: "SELECT UNICODE('') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT 0 AS \"r\"",
        },
        ConvertTestCase {
            description: "TYPEOF keeps captures anonymous even though the result schema names them",
            query: "SELECT TYPEOF(REGEXP_EXTRACT_GROUPS('abc', '(a)(b)')) AS r FROM input",
            expected_select: "SELECT 'STRUCT<STRING, STRING>' AS \"r\"",
        },
        ConvertTestCase {
            description: "STRUCT equality compares field by field, so a NULL field gives NULL as in BigQuery and not DuckDB's struct equality",
            query: "SELECT STRUCT(x1, 'a') = STRUCT(1, 'a') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT ((struct_extract(struct_pack(f1 := \"x1\", f2 := 'a'), 'f1') = struct_extract(struct_pack(f1 := CAST(1 AS BIGINT), f2 := 'a'), 'f1')) AND (struct_extract(struct_pack(f1 := \"x1\", f2 := 'a'), 'f2') = struct_extract(struct_pack(f1 := CAST(1 AS BIGINT), f2 := 'a'), 'f2'))) AS \"r\"",
        },
        ConvertTestCase {
            description: "UPPER of ß raises special_casing",
            query: "SELECT UPPER('a\u{df}') AS r FROM input ORDER BY ordinal",
            expected_select: "error('special_casing: UPPER of a character DuckDB cases otherwise')",
        },
        ConvertTestCase {
            description: "UPPER of ﬁ raises special_casing",
            query: "SELECT UPPER('a\u{fb01}') AS r FROM input ORDER BY ordinal",
            expected_select: "error('special_casing: UPPER of a character DuckDB cases otherwise')",
        },
        ConvertTestCase {
            description: "UPPER of ŉ raises special_casing",
            query: "SELECT UPPER('a\u{149}') AS r FROM input ORDER BY ordinal",
            expected_select: "error('special_casing: UPPER of a character DuckDB cases otherwise')",
        },
        ConvertTestCase {
            description: "UPPER of U+A7CF raises special_casing",
            query: "SELECT UPPER('a\u{a7cf}') AS r FROM input ORDER BY ordinal",
            expected_select: "error('special_casing: UPPER of a character DuckDB cases otherwise')",
        },
        ConvertTestCase {
            description: "LOWER of İ raises special_casing",
            query: "SELECT LOWER('a\u{130}') AS r FROM input ORDER BY ordinal",
            expected_select: "error('special_casing: LOWER of a character DuckDB cases otherwise')",
        },
        ConvertTestCase {
            description: "LOWER of Σ raises special_casing",
            query: "SELECT LOWER('a\u{3a3}') AS r FROM input ORDER BY ordinal",
            expected_select: "error('special_casing: LOWER of a character DuckDB cases otherwise')",
        },
        ConvertTestCase {
            description: "LOWER of U+1C89 raises special_casing",
            query: "SELECT LOWER('a\u{1c89}') AS r FROM input ORDER BY ordinal",
            expected_select: "error('special_casing: LOWER of a character DuckDB cases otherwise')",
        },
        ConvertTestCase {
            description: "LOWER of U+A7CE raises special_casing",
            query: "SELECT LOWER('a\u{a7ce}') AS r FROM input ORDER BY ordinal",
            expected_select: "error('special_casing: LOWER of a character DuckDB cases otherwise')",
        },
        ConvertTestCase {
            description: "LIKE takes BigQuery's backslash as its escape",
            query: "SELECT 'a%' LIKE 'a\\\\%' AS r FROM input ORDER BY ordinal",
            expected_select: "ESCAPE '\\'",
        },
        ConvertTestCase {
            description: "LIKE ALL joins one LIKE per pattern with AND",
            query: "SELECT 'ab' LIKE ALL ('a%', '%b') AS r FROM input ORDER BY ordinal",
            expected_select: " ESCAPE '\\' AND 'ab' LIKE ",
        },
        ConvertTestCase {
            description: "REPEAT of a literal raises past 1 MB at the count the width allows",
            query: "SELECT REPEAT('ab', x1) AS r FROM input ORDER BY ordinal",
            expected_select: "WHEN \"x1\" > 524288 THEN error('argument rejected: Output of REPEAT exceeds max allowed output size of 1MB')",
        },
        ConvertTestCase {
            description: "LPAD by a literal too small to reach 1 MB keeps no output guard",
            query: "SELECT LPAD('a', 3) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT lpad('a', 3, ' ') AS \"r\"",
        },
        ConvertTestCase {
            description: "EDIT_DISTANCE of literals folds, counting characters",
            query: "SELECT EDIT_DISTANCE('\u{e9}\u{1f600}', 'ab') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT 2 AS \"r\"",
        },
        ConvertTestCase {
            description: "INSTR from position 1 for occurrence 1 is strpos",
            query: "SELECT INSTR('banana', 'an', 1, 1) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT strpos('banana', 'an') AS \"r\"",
        },
        ConvertTestCase {
            description: "a BYTES pattern setting no flag keeps no case-folding guard",
            query: "SELECT REGEXP_CONTAINS(b'ab', b'^.b$') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT regexp_matches('ab', '^.b$') AS \"r\"",
        },
        ConvertTestCase {
            description: "a BYTES pattern setting the i flag raises bytes_case_folding over bytes above 0x7F",
            query: "SELECT REGEXP_CONTAINS(b'\\xe9', b'(?i)a') AS r FROM input ORDER BY ordinal",
            expected_select: "error('bytes_case_folding: REGEXP_CONTAINS with the i flag over a byte above 0x7F')",
        },
        ConvertTestCase {
            description: "CAST of BYTES to STRING FORMAT 'HEX' writes lower-case hex",
            query: "SELECT CAST(b'ab' AS STRING FORMAT 'HEX') AS r FROM input ORDER BY ordinal",
            expected_select: "lower(hex(",
        },
        ConvertTestCase {
            description: "a known DATE plus a known count of days too short to leave the range takes no guard",
            query: "SELECT DATE '2020-01-31' + 5 AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST((DATE '2020-01-31' + INTERVAL 5 DAY) AS DATE) AS \"r\"",
        },
        ConvertTestCase {
            description: "a count of days before a DATE moves the date as the count after it does",
            query: "SELECT 5 + DATE '2020-01-31' AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST((DATE '2020-01-31' + INTERVAL 5 DAY) AS DATE) AS \"r\"",
        },
        ConvertTestCase {
            description: "the last DATE plus a day keeps the range guard, since BigQuery raises",
            query: "SELECT DATE '9999-12-31' + 1 AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT (CASE WHEN NOT (CAST((DATE '9999-12-31' + INTERVAL 1 DAY) AS DATE) BETWEEN DATE '0001-01-01' AND DATE '9999-12-31') THEN error(",
        },
        ConvertTestCase {
            description: "a known INTERVAL over a known count divides exactly, where DuckDB's own division is 2 microseconds short",
            query: "SELECT INTERVAL '63250068:47:7.320631' HOUR TO SECOND / 3 AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT INTERVAL '21083356:15:42.44021' AS \"r\"",
        },
        ConvertTestCase {
            description: "a known INTERVAL of microseconds over a column divides only the microseconds",
            query: "SELECT INTERVAL '0:0:10.000001' HOUR TO SECOND / x1 AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT (CASE WHEN \"x1\" = 0 THEN error('Division by zero') ELSE to_microseconds(10000001 // \"x1\") END) AS \"r\"",
        },
        ConvertTestCase {
            description: "a local time a named zone repeats when clocks go back is its earlier instant, as BigQuery reads it",
            query: "SELECT TIMESTAMP '2016-11-06 01:30:00 America/Los_Angeles' AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT least(timezone('America/Los_Angeles', TIMESTAMP '2016-11-06 01:30:00'), CASE WHEN timezone('America/Los_Angeles', timezone('America/Los_Angeles', TIMESTAMP '2016-11-06 01:30:00' - INTERVAL 24 HOUR) + INTERVAL 24 HOUR) = TIMESTAMP '2016-11-06 01:30:00' THEN",
        },
        ConvertTestCase {
            description: "a zone BigQuery rejects raises its error rather than ICU's reading of the name",
            query: "SELECT DATETIME(TIMESTAMP '2016-07-30 12:00:00+00', 'PST') AS r FROM input ORDER BY ordinal",
            expected_select: "error('argument rejected: Invalid time zone: PST')",
        },
        ConvertTestCase {
            description: "a multibyte character across the compact offset split keeps the invalid zone error",
            query: "SELECT DATETIME(TIMESTAMP '2016-07-30 12:00:00+00', '+😀') AS r FROM input ORDER BY ordinal",
            expected_select: "error('argument rejected: Invalid time zone: +😀')",
        },
        ConvertTestCase {
            description: "a compact offset of three digits reads as hours and one minute digit",
            query: "SELECT TIMESTAMP '2016-07-30 12:34:56+055' AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT TIMESTAMPTZ '2016-07-30 12:34:56+05:05' AS \"r\"",
        },
        ConvertTestCase {
            description: "DATETIME_TRUNC of a DATE gives a DATETIME, and a month's start cannot leave the range",
            query: "SELECT DATETIME_TRUNC(DATE '2016-07-30', MONTH) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT date_trunc('month', CAST(DATE '2016-07-30' AS TIMESTAMP)) AS \"r\"",
        },
        ConvertTestCase {
            description: "a week's start can fall before BigQuery's first day, so it keeps the range guard",
            query: "SELECT DATE_TRUNC(DATETIME '0001-01-01 00:00:00', WEEK) AS r FROM input ORDER BY ordinal",
            expected_select: "THEN error('Overflow: date or time value out of BigQuery''s range')",
        },
        ConvertTestCase {
            description: "MAKE_INTERVAL of a column checks year * 12 and its sum with month against INT64 without abs, which overflows on INT64's minimum",
            query: "SELECT MAKE_INTERVAL(x1, 1) AS r FROM input ORDER BY ordinal",
            expected_select: "WHEN (NOT (\"x1\" BETWEEN -768614336404564650 AND 768614336404564650) OR NOT (\"x1\"::HUGEINT * 12 + 1 BETWEEN -9223372036854775808 AND 9223372036854775807)) THEN error('Overflow: int64 overflow')",
        },
        ConvertTestCase {
            description: "JUSTIFY_INTERVAL carries the whole interval's microseconds, not each part in turn",
            query: "SELECT JUSTIFY_INTERVAL(MAKE_INTERVAL(0, 1, -59, 49)) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT INTERVAL '-26 days -23:00:00' AS \"r\"",
        },
        ConvertTestCase {
            description: "JUSTIFY_DAYS of a column truncates its total days toward zero and keeps BigQuery's month limit",
            query: "SELECT JUSTIFY_DAYS(MAKE_INTERVAL(day => x1)) AS r FROM input ORDER BY ordinal",
            expected_select: "CASE WHEN abs(total_days) >= 3600030 THEN error(",
        },
        ConvertTestCase {
            description: "DATE_BUCKET of a known date by a known width from the default origin is DuckDB's time_bucket alone",
            query: "SELECT DATE_BUCKET(DATE '2016-07-30', INTERVAL 7 DAY) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT time_bucket(INTERVAL '7 days', DATE '2016-07-30', DATE '1950-01-01') AS \"r\"",
        },
        ConvertTestCase {
            description: "a month bucket from the 31st guards with its first start in year 1, the 31st of January, and needs no division by one month",
            query: "SELECT DATE_BUCKET(DATE_ADD(DATE '2016-07-30', INTERVAL x1 DAY), INTERVAL 1 MONTH, DATE '2000-01-31') AS r FROM input ORDER BY ordinal",
            expected_select: "END) < DATE '0001-01-31' THEN error('Overflow: date or time value out of BigQuery''s range') ELSE CAST(DATE '2000-01-31' + to_months(date_diff('month', DATE '2000-01-31',",
        },
        ConvertTestCase {
            description: "a one-day bucket starts on BigQuery's first day, so no value's bucket leaves the range",
            query: "SELECT DATE_BUCKET(DATE_ADD(DATE '2016-07-30', INTERVAL x1 DAY), INTERVAL 1 DAY) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT time_bucket(INTERVAL '1 days', (CASE",
        },
        ConvertTestCase {
            description: "a known width BigQuery rejects for TIMESTAMP_BUCKET folds to its error",
            query: "SELECT TIMESTAMP_BUCKET(TIMESTAMP '2016-07-30 00:00:00+00', INTERVAL 1 MONTH) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST(error('argument rejected: Bucket width INTERVAL",
        },
        ConvertTestCase {
            description: "an IPv6 address writes its first longest zero run as :: and leaves a lone zero group",
            query: "SELECT NET.IP_TO_STRING(NET.IP_FROM_STRING('1:0:0:2:0:0:3:4')) AS r, NET.IP_TO_STRING(NET.IP_FROM_STRING('1:0:2:3:4:5:6:7')) AS s FROM input ORDER BY ordinal",
            expected_select: "SELECT '1::2:0:0:3:4' AS \"r\", '1:0:2:3:4:5:6:7' AS \"s\"",
        },
        ConvertTestCase {
            description: "six zero groups then a nonzero one write the last four bytes as IPv4, as glibc does",
            query: "SELECT NET.IP_TO_STRING(NET.IP_FROM_STRING('::1:0')) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT '::0.1.0.0' AS \"r\"",
        },
        ConvertTestCase {
            description: "NET.HOST reads mailto:a as a user before @, and a bracketed IPv6 host up to its bracket",
            query: "SELECT NET.HOST('mailto:a@b.com') AS r, NET.HOST(' HTTPS://u@[::1]:80/x') AS s FROM input ORDER BY ordinal",
            expected_select: "SELECT 'b.com' AS \"r\", '[::1]' AS \"s\"",
        },
        ConvertTestCase {
            description: "INTERVAL n YEAR of a column raises BigQuery's INT64 overflow of n * 12 before the interval's range, without abs, which overflows on INT64's minimum",
            query: "SELECT INTERVAL x1 YEAR AS r FROM input ORDER BY ordinal",
            expected_select: "WHEN NOT (\"x1\" BETWEEN -768614336404564650 AND 768614336404564650) THEN error('Overflow: int64 overflow') WHEN NOT (\"x1\" BETWEEN -10000 AND 10000) THEN",
        },
        ConvertTestCase {
            description: "a literal division by zero folds to BigQuery's error",
            query: "SELECT 1 / 0 AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST(error('Division by zero') AS DOUBLE) AS \"r\"",
        },
        ConvertTestCase {
            description: "FORMAT_DATE writes %Y without padding, as strftime does not, and an hour element a DATE lacks as text",
            query: "SELECT FORMAT_DATE('%Y-%m-%d %H', DATE '0001-02-03') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT (CAST(year(DATE '0001-02-03') AS VARCHAR) || strftime(DATE '0001-02-03', '-%m-%d %%H')) AS \"r\"",
        },
        ConvertTestCase {
            description: "FORMAT_TIMESTAMP's %Z of a known offset folds to BigQuery's UTC-hhmm",
            query: "SELECT FORMAT_TIMESTAMP('%Z', TIMESTAMP '2016-01-01 00:00:00+00', '-03:30') AS r FROM input ORDER BY ordinal",
            expected_select: "'UTC-0330')",
        },
        ConvertTestCase {
            description: "a named zone's offset is cut toward zero to minutes, as BigQuery cuts local mean time's seconds",
            query: "SELECT FORMAT_TIMESTAMP('%H:%M', TIMESTAMP '0001-01-02 00:00:00+00', 'America/Los_Angeles') AS r FROM input ORDER BY ordinal",
            expected_select: "list_transform([(epoch_us(timezone('America/Los_Angeles', TIMESTAMPTZ '0001-01-02 00:00:00+00:00')) - epoch_us(TIMESTAMPTZ '0001-01-02 00:00:00+00:00')) // 60000000]",
        },
        ConvertTestCase {
            description: "STRING of a TIMESTAMP in a zone writes whole milliseconds as three digits and drops the offset's zero minutes",
            query: "SELECT STRING(TIMESTAMP '2016-07-30 12:34:56+00', '-07') AS r FROM input ORDER BY ordinal",
            expected_select: "WHEN microsecond((timezone('UTC', TIMESTAMPTZ '2016-07-30 12:34:56+00:00') + to_minutes(-420))) % 1000 = 0 THEN strftime((timezone('UTC', TIMESTAMPTZ '2016-07-30 12:34:56+00:00') + to_minutes(-420)), '.%g')",
        },
        ConvertTestCase {
            description: "PARSE_DATE of a literal folds to the date BigQuery reads",
            query: "SELECT PARSE_DATE('%Y%m%d', '20240101') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT DATE '2024-01-01' AS \"r\"",
        },
        ConvertTestCase {
            description: "PARSE_DATE of a literal day past its month folds to BigQuery's error",
            query: "SELECT PARSE_DATE('%Y-%m-%d', '2016-02-30') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST(error('argument rejected: Out-of-range datetime field in parsing function') AS DATE) AS \"r\"",
        },
        ConvertTestCase {
            description: "PARSE_DATE of a column fails where BigQuery's greedy %Y would read a digit the expression left to %m",
            query: "SELECT PARSE_DATE('%Y%m%d', CAST(x1 AS STRING)) AS r FROM input ORDER BY ordinal",
            expected_select: "length(parsed['year']) < 4",
        },
        ConvertTestCase {
            description: "a zone whose history before 1970 ICU reads as another zone's raises before 1970",
            query: "SELECT DATETIME(TIMESTAMP '1960-01-01 00:00:00+00', 'Europe/Amsterdam') AS r FROM input ORDER BY ordinal",
            expected_select: "error('statement unsupported: DuckDB time zone data differs from BigQuery for this zone before 1970')",
        },
        ConvertTestCase {
            description: "PERCENTILE_DISC at 1 is the partition's largest value, at index ceil(n * p) - 1",
            query: "SELECT PERCENTILE_DISC(x1, 1) OVER () AS r FROM input ORDER BY ordinal",
            expected_select: "CASE WHEN len(s) = 0 THEN NULL ELSE s[len(s)] END",
        },
        ConvertTestCase {
            description: "PERCENTILE_CONT with RESPECT NULLS counts the NULLs, sorted before NaN, and interpolates from a NULL to the value above it",
            query: "SELECT PERCENTILE_CONT(f, 0.25 RESPECT NULLS) OVER () AS r FROM input ORDER BY ordinal",
            expected_select: "list_concat(list_filter(list(\"f\") OVER (), lambda v: v IS NULL), list_transform(list_sort(",
        },
        ConvertTestCase {
            description: "PERCENTILE_CONT with RESPECT NULLS takes the value above where the one below is NULL",
            query: "SELECT PERCENTILE_CONT(f, 0.25 RESPECT NULLS) OVER () AS r FROM input ORDER BY ordinal",
            expected_select: "WHEN s[((len(s) - 1) >> 2) + 1] IS NULL THEN s[((len(s) - 1) >> 2) + 2] ELSE",
        },
        ConvertTestCase {
            description: "PERCENTILE_DISC with RESPECT NULLS counts the NULLs and sorts them first",
            query: "SELECT PERCENTILE_DISC(x1, 0 RESPECT NULLS) OVER () AS r FROM input ORDER BY ordinal",
            expected_select: "list_concat(list_filter(list(\"x1\") OVER (), lambda v: v IS NULL), list_sort(",
        },
        ConvertTestCase {
            description: "an untyped NULL cast to JSON stays SQL NULL, not the JSON value null",
            query: "SELECT CAST(NULL AS JSON) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST(NULL AS JSON) AS \"r\"",
        },
        ConvertTestCase {
            description: "JSON_KEYS stops at arrays and at the requested object depth",
            query: r#"SELECT JSON_KEYS(JSON '{"a.b":{"x":1},"c":[{"y":2}]}', 2) AS r FROM input"#,
            expected_select: "WHERE t.type = 'OBJECT' AND t.depth < 2) SELECT path FROM paths WHERE depth > 0) AS keys ORDER BY path",
        },
        ConvertTestCase {
            description: "JSON_FLATTEN visits nested arrays in order but stops at objects",
            query: r#"SELECT JSON_FLATTEN(JSON '[[1], {"a": [2]}, null, []]') AS r FROM input"#,
            expected_select: "WHERE type <> 'ARRAY' AND NOT contains(fullkey, '.') ORDER BY id",
        },
        ConvertTestCase {
            description: "JSON_EXTRACT and JSON_QUERY of a JSON-formatted STRING are SQL NULL where the path selects a JSON null",
            query: "SELECT JSON_EXTRACT(CAST(x1 AS STRING), '$') AS r, JSON_QUERY('{\"a\": null}', '$.a') AS s FROM input ORDER BY ordinal",
            expected_select: "ELSE NULLIF(CAST(json_extract('{\"a\": null}', '$.a') AS VARCHAR), 'null') END) AS \"s\"",
        },
        ConvertTestCase {
            description: "a case-insensitive COLLATE result column no clause reads is its value, which a collation leaves alone",
            query: "SELECT COLLATE(CAST(x1 AS STRING), 'und:ci') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST(\"x1\" AS VARCHAR) AS \"r\" FROM \"input\" ORDER BY \"ordinal\"",
        },
        ConvertTestCase {
            description: "the binary collation is every STRING's, so COLLATE to it is its value wherever it is read",
            query: "SELECT COLLATE(CAST(x1 AS STRING), '') = '1' AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT (CAST(\"x1\" AS VARCHAR) = '1') AS \"r\"",
        },
        ConvertTestCase {
            description: "NORMALIZE NFD of a precomposed letter, which BigQuery decomposes and DuckDB cannot, raises",
            query: "SELECT NORMALIZE('é', NFD) AS r FROM input ORDER BY ordinal",
            expected_select: "CAST(error('unicode_normalization: NORMALIZE NFD of a character DuckDB does not normalize alike') AS VARCHAR) AS \"r\"",
        },
        ConvertTestCase {
            description: "NORMALIZE NFD of a lone combining mark, which its quick check marks, raises",
            query: "SELECT NORMALIZE('\u{301}', NFD) AS r FROM input ORDER BY ordinal",
            expected_select: "CAST(error('unicode_normalization: NORMALIZE NFD of a character DuckDB does not normalize alike') AS VARCHAR) AS \"r\"",
        },
        ConvertTestCase {
            description: "NORMALIZE NFKD of an emoji and CJK text, which its quick check accepts, is the text unchanged",
            query: "SELECT NORMALIZE('😀漢字', NFKD) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT '😀漢字' AS \"r\"",
        },
        ConvertTestCase {
            description: "NORMALIZE NFD of a column raises only for text holding a character its quick check marks",
            query: "SELECT NORMALIZE(CAST(x1 AS STRING), NFD) AS r FROM input ORDER BY ordinal",
            expected_select: "THEN error('unicode_normalization: NORMALIZE NFD of a character DuckDB does not normalize alike') ELSE CAST(\"x1\" AS VARCHAR) END",
        },
        ConvertTestCase {
            description: "NORMALIZE_AND_CASEFOLD of accented capitals the quick check accepts is DuckDB's lower",
            query: "SELECT NORMALIZE_AND_CASEFOLD('É😀 Ü') AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT lower('É😀 Ü') AS \"r\"",
        },
        ConvertTestCase {
            description: "NORMALIZE_AND_CASEFOLD of a sharp s, which folds to ss where DuckDB's lower keeps it, raises",
            query: "SELECT NORMALIZE_AND_CASEFOLD('ß') AS r FROM input ORDER BY ordinal",
            expected_select: "CAST(error('unicode_normalization: NORMALIZE_AND_CASEFOLD NFC of a character DuckDB does not normalize alike') AS VARCHAR) AS \"r\"",
        },
    ];
    for test_case in test_cases {
        let sql = format!("{FIXTURE}{}", test_case.query);
        let converted = analyze(&sql).unwrap_or_else(|refusal| {
            panic!("{}: refused: {}", test_case.description, refusal.reason)
        });
        assert!(
            converted.sql.contains(test_case.expected_select),
            "{}: {}",
            test_case.description,
            converted.sql
        );
    }
}

#[test]
fn given_a_recursive_counter_when_converted_then_the_last_step_can_cross_the_bound() {
    let test_cases = [
        ConvertTestCase {
            description: "the predicate tests the previous value, not the next one",
            query: "WITH RECURSIVE r AS (SELECT 2 AS n UNION ALL SELECT n + 3 FROM r WHERE n < 6) SELECT n FROM r ORDER BY n",
            expected_select: "generate_series(2, 8, 3)",
        },
        ConvertTestCase {
            description: "the seed remains when the first step fails its predicate",
            query: "WITH RECURSIVE ids AS (SELECT 9 AS id UNION ALL SELECT id + 1 FROM ids WHERE id < 3) SELECT id FROM ids",
            expected_select: "generate_series(9, 9, 1)",
        },
    ];
    for test_case in test_cases {
        let converted = analyze(test_case.query).expect(test_case.description);
        assert!(
            converted.sql.contains(test_case.expected_select),
            "{}: {}",
            test_case.description,
            converted.sql
        );
    }
}

#[test]
fn given_a_form_no_rule_proves_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "an analyzer must be named",
            query: "SELECT TEXT_ANALYZE('a', 'NO_OP_ANALYZER') AS r FROM input",
            expected_construct: "fn:TEXT_ANALYZE",
            expected_reason: "named argument",
        },
        RefuseTestCase {
            description: "a query parameter is not a system variable",
            query: "SELECT @time_zone AS z FROM input",
            expected_construct: "node:parameter",
            expected_reason: "no rule converts parameter",
        },
        RefuseTestCase {
            description: "a filter that keeps rows cannot establish their array order",
            query: "SELECT ARRAY(SELECT x1 FROM input WHERE TRUE) AS r",
            expected_construct: "node:subquery",
            expected_reason: "without ORDER BY",
        },
        RefuseTestCase {
            description: "a row with ambiguous field names cannot rely on DuckDB renaming them",
            query: "SELECT ARRAY(SELECT AS STRUCT x1 AS n, ordinal AS N FROM input ORDER BY ordinal) AS r",
            expected_construct: "node:select",
            expected_reason: "distinct scalar fields",
        },
        RefuseTestCase {
            description: "a JSON_KEYS depth of zero is not unlimited",
            query: "SELECT JSON_KEYS(JSON '{}', 0) AS r FROM input",
            expected_construct: "fn:JSON_KEYS",
            expected_reason: "positive constant",
        },
        RefuseTestCase {
            description: "an unqualified name both joined relations have, which BigQuery rejects as ambiguous",
            query: "SELECT x1 AS r FROM input AS a JOIN input AS b ON a.ordinal = b.ordinal",
            expected_construct: "node:column",
            expected_reason: "several columns",
        },
        RefuseTestCase {
            description: "a USING join of FLOAT64 columns, whose NaN and -0.0 keys the engines match apart",
            query: "SELECT a.ordinal AS r FROM input AS a JOIN input AS b USING (f)",
            expected_construct: "node:group_by",
            expected_reason: "FLOAT64 key",
        },
        RefuseTestCase {
            description: "a subquery reading a column of an unnamed FROM subquery around it, which no relation name qualifies in DuckDB",
            query: "SELECT EXISTS(SELECT 1 FROM input AS i WHERE i.x1 = y) AS r FROM (SELECT x1 AS y FROM input)",
            expected_construct: "node:column",
            expected_reason: "no rule reads unqualified",
        },
        RefuseTestCase {
            description: "a subquery's aggregate over a column of the row around it, which DuckDB would compute over the outer rows",
            query: "SELECT (SELECT COUNT(o.x1) FROM input AS i) AS r FROM input AS o",
            expected_construct: "node:column",
            expected_reason: "qualified column",
        },
        RefuseTestCase {
            description: "ORDER BY a select item named as a joined column, which BigQuery reads as the item and DuckDB as the column",
            query: "SELECT -b.o AS o, -b.p AS p FROM input AS a JOIN (SELECT ordinal AS o, x1 AS p FROM input) AS b ON a.ordinal = b.o ORDER BY p",
            expected_construct: "node:order_by",
            expected_reason: "ORDER BY could read",
        },
        RefuseTestCase {
            description: "LIMIT without ORDER BY, whose rows BigQuery keeps in no stated order",
            query: "SELECT x1 FROM input LIMIT 1",
            expected_construct: "node:limit",
            expected_reason: "without ORDER BY",
        },
        RefuseTestCase {
            description: "APPROX_COUNT_DISTINCT, whose estimate comes from a sketch BigQuery does not publish",
            query: "SELECT APPROX_COUNT_DISTINCT(x1) AS r FROM input",
            expected_construct: "fn:APPROX_COUNT_DISTINCT",
            expected_reason: "does not publish",
        },
        RefuseTestCase {
            description: "APPROX_QUANTILES with IGNORE NULLS, which the parser reads as an aggregate node",
            query: "SELECT APPROX_QUANTILES(x1, 2 IGNORE NULLS) AS r FROM input",
            expected_construct: "fn:APPROX_QUANTILES",
            expected_reason: "does not publish",
        },
        RefuseTestCase {
            description: "a case-insensitive COLLATE a comparison reads, which BigQuery compares ignoring case",
            query: "SELECT COLLATE(CAST(x1 AS STRING), 'und:ci') = 'A' AS r FROM input",
            expected_construct: "fn:COLLATE",
            expected_reason: "only a result column's value converts",
        },
        RefuseTestCase {
            description: "a case-insensitive COLLATE result column ORDER BY reads by its name",
            query: "SELECT COLLATE(CAST(x1 AS STRING), 'und:ci') AS r FROM input ORDER BY r",
            expected_construct: "fn:COLLATE",
            expected_reason: "only a result column's value converts",
        },
        RefuseTestCase {
            description: "a case-insensitive COLLATE result column GROUP BY reads by its position",
            query: "SELECT COLLATE(CAST(x1 AS STRING), 'und:ci') AS r FROM input GROUP BY 1",
            expected_construct: "fn:COLLATE",
            expected_reason: "only a result column's value converts",
        },
        RefuseTestCase {
            description: "a case-insensitive COLLATE result column of a subquery, which the query around it may compare",
            query: "SELECT r FROM (SELECT COLLATE(CAST(x1 AS STRING), 'und:ci') AS r FROM input)",
            expected_construct: "fn:COLLATE",
            expected_reason: "only a result column's value converts",
        },
        RefuseTestCase {
            description: "ROW_NUMBER over a window that orders no rows",
            query: "SELECT ROW_NUMBER() OVER () AS r FROM input",
            expected_construct: "fn:ROW_NUMBER",
            expected_reason: "orders its rows",
        },
        RefuseTestCase {
            description: "DISTINCT INTERVAL values, of which BigQuery keeps whichever spelling the first row has",
            query: "SELECT DISTINCT MAKE_INTERVAL(day => x1) AS r FROM input",
            expected_construct: "node:group_by",
            expected_reason: "INTERVAL key",
        },
        RefuseTestCase {
            description: "a pipe SELECT after ORDER BY whose item takes a name the ORDER BY read as a column",
            query: "FROM input |> ORDER BY x1 |> SELECT ordinal AS x1",
            expected_construct: "node:order_by",
            expected_reason: "the pipe's earlier ORDER BY reads",
        },
        RefuseTestCase {
            description: "a pipe ORDER BY whose order a later block would read as an unordered subquery",
            query: "FROM input |> ORDER BY ordinal |> SELECT x1 |> WHERE x1 > 0",
            expected_construct: "node:pipe_operator",
            expected_reason: "keeps a pipe ORDER BY's order",
        },
        RefuseTestCase {
            description: "a UNION ALL of an INT64 and a FLOAT64 column, which BigQuery widens",
            query: "SELECT x1 FROM input UNION ALL SELECT f FROM input",
            expected_construct: "node:union",
            expected_reason: "differ in number or type",
        },
        RefuseTestCase {
            description: "UNION ALL BY NAME cannot pad missing columns with NULL",
            query: "SELECT x1 FROM input UNION ALL BY NAME SELECT ordinal FROM input",
            expected_construct: "node:union",
            expected_reason: "same unique names",
        },
        RefuseTestCase {
            description: "UNION BY NAME cannot reuse a matching right column for two left columns",
            query: "SELECT x1, x1 FROM input UNION ALL BY NAME SELECT x1, ordinal FROM input",
            expected_construct: "node:union",
            expected_reason: "same unique names",
        },
        RefuseTestCase {
            description: "UNPIVOT cannot widen an INT64 column to match a FLOAT64 column",
            query: "SELECT * FROM input UNPIVOT (v FOR k IN (x1, f))",
            expected_construct: "node:unpivot",
            expected_reason: "identical column types",
        },
        RefuseTestCase {
            description: "PIVOT cannot drop DISTINCT from the sum",
            query: "SELECT * FROM (SELECT x1, 'a' AS k FROM input) PIVOT (SUM(DISTINCT x1) FOR k IN ('a'))",
            expected_construct: "node:pivot",
            expected_reason: "one built-in SUM",
        },
        RefuseTestCase {
            description: "a cast between arrays of other element types, which BigQuery rejects",
            query: "SELECT CAST([1.5] AS ARRAY<INT64>) AS r FROM input",
            expected_construct: "cast:ARRAY",
            expected_reason: "no rule casts ARRAY<FLOAT64> to ARRAY<INT64>",
        },
        RefuseTestCase {
            description: "a RANGE offset, which measures the order key's values rather than counting rows",
            query: "SELECT COUNT(x1) OVER (ORDER BY f RANGE 2 PRECEDING) AS r FROM input",
            expected_construct: "node:frame",
            expected_reason: "one INT64 key",
        },
        RefuseTestCase {
            description: "RANK over a window that orders nothing, which BigQuery rejects",
            query: "SELECT RANK() OVER (PARTITION BY x1) AS r FROM input",
            expected_construct: "fn:RANK",
            expected_reason: "orders its rows",
        },
        RefuseTestCase {
            description: "STRING_AGG ordered by a constant, which the engines need not read alike",
            query: "SELECT STRING_AGG(CAST(x1 AS STRING) ORDER BY 1) AS r FROM input",
            expected_construct: "node:ordered",
            expected_reason: "by a constant",
        },
        RefuseTestCase {
            description: "an aggregate with LIMIT, which DuckDB's has no form of",
            query: "SELECT COUNT(x1 LIMIT 1) AS r FROM input",
            expected_construct: "fn:COUNT",
            expected_reason: "takes no LIMIT",
        },
        RefuseTestCase {
            description: "a FLOAT64 GROUP BY key, whose group keeps -0.0 or 0.0 differently on DuckDB",
            query: "SELECT f FROM input GROUP BY f",
            expected_construct: "node:group_by",
            expected_reason: "FLOAT64 key",
        },
        RefuseTestCase {
            description: "DISTINCT over a FLOAT64 item, for the same reason",
            query: "SELECT DISTINCT f FROM input",
            expected_construct: "node:group_by",
            expected_reason: "FLOAT64 key",
        },
        RefuseTestCase {
            description: "MAX of DISTINCT FLOAT64, which returns the zero DISTINCT keeps with its sign",
            query: "SELECT MAX(DISTINCT f) AS r FROM input",
            expected_construct: "node:group_by",
            expected_reason: "FLOAT64 key",
        },
        RefuseTestCase {
            description: "GROUP BY ALL over items that read no column",
            query: "SELECT 'k' AS k FROM input GROUP BY ALL",
            expected_construct: "node:group_by",
            expected_reason: "groups by no select item",
        },
        RefuseTestCase {
            description: "HAVING when a select alias shadows a column, so a bare name in it could mean either",
            query: "SELECT ordinal AS x1 FROM input GROUP BY x1 HAVING x1 > 0",
            expected_construct: "node:having",
            expected_reason: "shares its name with a column",
        },
        RefuseTestCase {
            description: "a GROUP BY ordinal past the select list",
            query: "SELECT x1 FROM input GROUP BY 2",
            expected_construct: "node:group_by",
            expected_reason: "names no select item",
        },
        RefuseTestCase {
            description: "a parenthesized list of keys outside GROUPING SETS",
            query: "SELECT x1, ordinal FROM input GROUP BY (x1, ordinal)",
            expected_construct: "node:group_by",
            expected_reason: "parenthesized list",
        },
        RefuseTestCase {
            description: "an interval with a nonzero digit below a microsecond, which DuckDB cannot hold",
            query: "SELECT INTERVAL '0:0:0.0000001' HOUR TO SECOND AS r FROM input ORDER BY ordinal",
            expected_construct: "node:interval",
            expected_reason: "below a microsecond",
        },
        RefuseTestCase {
            description: "a count of days past BigQuery's limit, which BigQuery rejects",
            query: "SELECT INTERVAL 3660001 DAY AS r FROM input ORDER BY ordinal",
            expected_construct: "node:interval",
            expected_reason: "more than 3660000 Days",
        },
        RefuseTestCase {
            description: "a range literal requires a space after its comma",
            query: "SELECT RANGE<DATE> '[2020-01-01,2020-02-01)' AS r FROM input ORDER BY ordinal",
            expected_construct: "cast:UNKNOWN",
            expected_reason: "is not a RANGE<DATE> BigQuery reads",
        },
        RefuseTestCase {
            description: "timestamp bounds ordered as text but not in UTC: 10:00 UTC is after 11:00+05:00",
            query: "SELECT RANGE<TIMESTAMP> '[2020-01-01 10:00:00+00, 2020-01-01 11:00:00+05:00)' AS r FROM input ORDER BY ordinal",
            expected_construct: "cast:UNKNOWN",
            expected_reason: "not before its end",
        },
        RefuseTestCase {
            description: "a NULL already typed as STRING cannot be cast to JSON",
            query: "SELECT CAST(CAST(NULL AS STRING) AS JSON) AS r FROM input ORDER BY ordinal",
            expected_construct: "cast:VARIANT",
            expected_reason: "BigQuery casts no STRING to JSON",
        },
        RefuseTestCase {
            description: "a STRING cast to JSON, which BigQuery rejects, names the JSON type's cast key, so the refusal counts against JSON and not against CAST",
            query: "SELECT CAST('1' AS JSON) AS r FROM input ORDER BY ordinal",
            expected_construct: "cast:VARIANT",
            expected_reason: "BigQuery casts no STRING to JSON",
        },
        RefuseTestCase {
            description: "a STRING SAFE_CAST to INTERVAL names the INTERVAL type's cast key",
            query: "SELECT SAFE_CAST(CAST(x1 AS STRING) AS INTERVAL) AS r FROM input ORDER BY ordinal",
            expected_construct: "cast:INTERVAL",
            expected_reason: "no rule casts STRING to INTERVAL",
        },
        RefuseTestCase {
            description: "RANGE_SESSIONIZE of a table with a column named as one the conversion adds, which would shadow it",
            query: ", t AS (SELECT ordinal AS k, RANGE(DATE '2020-01-01', DATE '2020-02-01') AS r, ordinal AS `reach#` FROM input) SELECT k FROM RANGE_SESSIONIZE(TABLE t, 'r', ['k']) ORDER BY k",
            expected_construct: "fn:RANGE_SESSIONIZE",
            expected_reason: "column named `reach#`",
        },
        RefuseTestCase {
            description: "a DATETIME range literal whose bounds name one instant with different fractions, which BigQuery rejects",
            query: "SELECT RANGE<DATETIME> '[2020-01-01 00:00:00, 2020-01-01 00:00:00.000)' AS r FROM input ORDER BY ordinal",
            expected_construct: "cast:UNKNOWN",
            expected_reason: "not before its end",
        },
        RefuseTestCase {
            description: "RANGE_SESSIONIZE by an option BigQuery does not document",
            query: ", t AS (SELECT ordinal AS k, RANGE(DATE '2020-01-01', DATE '2020-02-01') AS r FROM input) SELECT k FROM RANGE_SESSIONIZE(TABLE t, 'r', ['k'], 'TOUCHES') ORDER BY k",
            expected_construct: "fn:RANGE_SESSIONIZE",
            expected_reason: "other than 'MEETS' or 'OVERLAPS'",
        },
        RefuseTestCase {
            description: "GENERATE_RANGE_ARRAY by a step of two parts, which BigQuery rejects",
            query: "SELECT GENERATE_RANGE_ARRAY(RANGE<DATE> '[2020-01-01, 2020-02-01)', INTERVAL '1 1' DAY TO HOUR) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:GENERATE_RANGE_ARRAY",
            expected_reason: "one positive part",
        },
        RefuseTestCase {
            description: "intervals compare differently in DuckDB, which counts a month as 30 days",
            query: "SELECT INTERVAL 1 MONTH = INTERVAL 30 DAY AS r FROM input ORDER BY ordinal",
            expected_construct: "node:eq",
            expected_reason: "a month as 30 days",
        },
        RefuseTestCase {
            description: "a literal NULL beside an INTERVAL, which BigQuery rejects",
            query: "SELECT INTERVAL 1 DAY * NULL AS r FROM input ORDER BY ordinal",
            expected_construct: "node:mul",
            expected_reason: "literal NULL operand",
        },
        RefuseTestCase {
            description: "an abbreviation ICU reads but BigQuery rejects as a zone",
            query: "SELECT TIMESTAMP '2016-11-06 01:30:00 PST' AS r FROM input ORDER BY ordinal",
            expected_construct: "node:literal",
            expected_reason: "SQLBabel reads as BigQuery does",
        },
        RefuseTestCase {
            description: "a zone name in another case, which BigQuery reads case-sensitively",
            query: "SELECT TIMESTAMP '2016-11-06 01:30:00 america/los_angeles' AS r FROM input ORDER BY ordinal",
            expected_construct: "node:literal",
            expected_reason: "SQLBabel reads as BigQuery does",
        },
        RefuseTestCase {
            description: "an offset past 14 hours, which BigQuery rejects",
            query: "SELECT TIMESTAMP '2016-07-30 12:34:56+15' AS r FROM input ORDER BY ordinal",
            expected_construct: "node:literal",
            expected_reason: "SQLBabel reads as BigQuery does",
        },
        RefuseTestCase {
            description: "SAFE. on an interval function, which BigQuery rejects",
            query: "SELECT SAFE.JUSTIFY_DAYS(MAKE_INTERVAL(0, 1)) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:SAFE.JUSTIFY_DAYS",
            expected_reason: "rejects the SAFE. prefix",
        },
        RefuseTestCase {
            description: "SAFE. on a NET function, which BigQuery rejects",
            query: "SELECT SAFE.NET.IP_FROM_STRING('1.2.3.4') AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:SAFE.NET.IP_FROM_STRING",
            expected_reason: "rejects the SAFE. prefix",
        },
        RefuseTestCase {
            description: "NUMERIC math is computed in decimal by BigQuery",
            query: "SELECT EXP(CAST(1 AS NUMERIC)) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:EXP",
            expected_reason: "NUMERIC in decimal",
        },
        RefuseTestCase {
            description: "an unordered set of split points has no bin numbering",
            query: "SELECT ML.BUCKETIZE(x1, [5, 1]) AS r FROM input",
            expected_construct: "fn:ML.BUCKETIZE",
            expected_reason: "no rule converts ML.BUCKETIZE",
        },
        RefuseTestCase {
            description: "the scaler cannot silently discard a partition",
            query: "SELECT ML.MIN_MAX_SCALER(x1) OVER (PARTITION BY x1) AS r FROM input",
            expected_construct: "fn:ML.MIN_MAX_SCALER",
            expected_reason: "qualified window call",
        },
        RefuseTestCase {
            description: "a derived input has no proven upper bound for discrete quartiles",
            query: ", expanded AS (SELECT x1 FROM input UNION ALL SELECT x1 FROM input) SELECT ML.ROBUST_SCALER(x1) OVER () AS r FROM expanded",
            expected_construct: "fn:ML.ROBUST_SCALER",
            expected_reason: "allow estimate",
        },
        RefuseTestCase {
            description: "a third quantile bucket needs additional boundaries",
            query: "SELECT ML.QUANTILE_BUCKETIZE(x1, 3) OVER () AS r FROM input",
            expected_construct: "fn:ML.QUANTILE_BUCKETIZE",
            expected_reason: "qualified window call",
        },
        RefuseTestCase {
            description: "a zero vocabulary limit is not the default",
            query: ", labels AS (SELECT CAST(x1 AS STRING) AS s FROM input) SELECT ML.LABEL_ENCODER(s, 0) OVER () AS r FROM labels",
            expected_construct: "fn:ML.LABEL_ENCODER",
            expected_reason: "qualified window call",
        },
        RefuseTestCase {
            description: "dropping the most frequent label would change the indices",
            query: ", labels AS (SELECT CAST(x1 AS STRING) AS s FROM input) SELECT ML.ONE_HOT_ENCODER(s, 'most_frequent') OVER () AS r FROM labels",
            expected_construct: "fn:ML.ONE_HOT_ENCODER",
            expected_reason: "qualified window call",
        },
        RefuseTestCase {
            description: "a degree-three polynomial needs additional terms",
            query: "SELECT ML.POLYNOMIAL_EXPAND(STRUCT(x1 AS a, ordinal AS b), 3) AS r FROM input",
            expected_construct: "fn:ML.POLYNOMIAL_EXPAND",
            expected_reason: "no rule converts ML.POLYNOMIAL_EXPAND",
        },
        RefuseTestCase {
            description: "a generated square cannot reuse an input field name",
            query: "SELECT ML.POLYNOMIAL_EXPAND(STRUCT(x1 AS a, ordinal AS a_a), 2) AS r FROM input",
            expected_construct: "fn:ML.POLYNOMIAL_EXPAND",
            expected_reason: "no rule converts ML.POLYNOMIAL_EXPAND",
        },
        RefuseTestCase {
            description: "a range of n-gram widths cannot be treated as a single width",
            query: "SELECT ML.NGRAMS(['a', 'b'], [1, 2]) AS r FROM input",
            expected_construct: "fn:ML.NGRAMS",
            expected_reason: "no rule converts ML.NGRAMS",
        },
        RefuseTestCase {
            description: "a distance with an explicit metric cannot default to Euclidean distance",
            query: "SELECT ML.DISTANCE([1.0], [2.0], 'COSINE') AS r FROM input",
            expected_construct: "fn:ML.DISTANCE",
            expected_reason: "with 3 arguments",
        },
        RefuseTestCase {
            description: "DuckDB's cbrt is not correctly rounded and no C library bound allows a ULP",
            query: "SELECT CBRT(f) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:CBRT",
            expected_reason: "not correctly rounded",
        },
        RefuseTestCase {
            description: "a SAFE. call outside its rule's types names the SAFE. function",
            query: "SELECT SAFE.LN(CAST(2 AS NUMERIC)) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:SAFE.LN",
            expected_reason: "NUMERIC in decimal",
        },
        RefuseTestCase {
            description: "a number cast to STRING with a FORMAT clause names the format syntax, not CAST",
            query: "SELECT CAST(x1 AS STRING FORMAT '999') AS r FROM input ORDER BY ordinal",
            expected_construct: "syntax:cast_number_format",
            expected_reason: "FORMAT clause",
        },
        RefuseTestCase {
            description: "a format element with a width, which no rule writes",
            query: "SELECT FORMAT_DATE('%10Y', DATE '2016-01-01') AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:FORMAT_DATE",
            expected_reason: "format element %10Y",
        },
        RefuseTestCase {
            description: "an hour element in PARSE_DATE, which BigQuery rejects for a DATE",
            query: "SELECT PARSE_DATE('%Y %H', '2016 01') AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:PARSE_DATE",
            expected_reason: "BigQuery rejects the format element %H",
        },
        RefuseTestCase {
            description: "a month name followed by a letter, which glibc reads by name length but the expression could split otherwise",
            query: "SELECT PARSE_DATE('%Y %bx', '2016 Julx') AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:PARSE_DATE",
            expected_reason: "month or weekday name followed by a literal letter",
        },
        RefuseTestCase {
            description: "a DATE text with a two-digit year, where BigQuery needs four digits",
            query: "SELECT CAST('20-01-01' AS DATE) AS r FROM input ORDER BY ordinal",
            expected_construct: "node:literal",
            expected_reason: "`20-01-01` is not a DATE literal",
        },
        RefuseTestCase {
            description: "a TIME whose seconds end in a dot with no digit after it",
            query: "SELECT TIME '12:00:00.' AS r FROM input ORDER BY ordinal",
            expected_construct: "node:literal",
            expected_reason: "`12:00:00.` is not a TIME literal",
        },
        RefuseTestCase {
            description: "%J of a TIMESTAMP, which no recorded result shows",
            query: "SELECT FORMAT_TIMESTAMP('%J', TIMESTAMP '2020-01-01 00:00:00+00') AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:FORMAT_TIMESTAMP",
            expected_reason: "format element %J",
        },
        RefuseTestCase {
            description: "month buckets from an origin on the 30th, where ZetaSQL compares against the unclamped day",
            query: "SELECT DATE_BUCKET(DATE '2020-02-29', INTERVAL 1 MONTH, DATE '2020-01-30') AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:DATE_BUCKET",
            expected_reason: "by months from an origin",
        },
        RefuseTestCase {
            description: "%J of a TIME, which BigQuery reads on 1970-01-01",
            query: "SELECT FORMAT_TIME('%J', TIME '01:00:00') AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:FORMAT_TIME",
            expected_reason: "format element %J",
        },
    ];
    for test_case in test_cases {
        let refusal =
            analyze(&format!("{FIXTURE}{}", test_case.query)).expect_err(test_case.description);
        assert_eq!(
            refusal
                .construct
                .map(|construct| construct.key())
                .as_deref(),
            Some(test_case.expected_construct),
            "{}",
            test_case.description
        );
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refusal.reason
        );
    }
}

#[test]
fn given_clock_calls_when_converted_then_they_read_one_instant_in_the_requested_zone() {
    let test_cases = [
        ClockTestCase {
            description: "CURRENT_TIMESTAMP",
            expected_sql: Some("get_current_timestamp()"),
        },
        ClockTestCase {
            description: "CURRENT_DATETIME()",
            expected_sql: Some("timezone('UTC', get_current_timestamp())"),
        },
        ClockTestCase {
            description: "CURRENT_DATE",
            expected_sql: Some("CAST(timezone('UTC', get_current_timestamp()) AS DATE)"),
        },
        ClockTestCase {
            description: "CURRENT_TIME('+05:30')",
            expected_sql: Some(
                "CAST((timezone('UTC', get_current_timestamp()) + to_minutes(330)) AS TIME)",
            ),
        },
        ClockTestCase {
            description: "CURRENT_TIMESTAMP('UTC')",
            expected_sql: None,
        },
        ClockTestCase {
            description: "CURRENT_DATE(CAST(NULL AS INT64))",
            expected_sql: None,
        },
        ClockTestCase {
            description: "CURRENT_USER",
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let call = test_case.description;
        let result = analyze(&format!("{FIXTURE}SELECT {call} AS r FROM input"));
        assert_eq!(
            result.is_ok(),
            test_case.expected_sql.is_some(),
            "{}",
            test_case.description
        );
        result
            .inspect(|converted| {
                let expected = test_case.expected_sql.expect(test_case.description);
                assert!(
                    converted.sql.contains(expected),
                    "{}: {}",
                    test_case.description,
                    converted.sql
                );
                assert!(
                    converted
                        .provenance
                        .divergences
                        .contains_key("current_time"),
                    "{}",
                    test_case.description
                );
                assert!(
                    !converted.provenance.divergences.contains_key("zone_rules"),
                    "{}",
                    test_case.description
                );
            })
            .ok();
    }
}

#[test]
fn given_a_zone_when_converted_then_only_reading_a_regions_rules_relies_on_zone_rules() {
    let test_cases = [
        ZoneRulesTestCase {
            description: "the current date in a region also reads that region's rules",
            query: "SELECT CURRENT_DATE('America/Havana') AS r FROM input",
            expected_constructs: &["fn:CURRENT_DATE"],
        },
        ZoneRulesTestCase {
            description: "a region name in a TIMESTAMP literal reads that region's rules",
            query: "SELECT TIMESTAMP '2026-11-02 00:00:00 America/Havana' AS r FROM input",
            expected_constructs: &["node:literal"],
        },
        ZoneRulesTestCase {
            description: "a region name as a function's zone reads that region's rules",
            query: "SELECT DATETIME(TIMESTAMP '2026-11-02 00:00:00+00', 'America/Havana') AS r FROM input",
            expected_constructs: &["fn:DATETIME"],
        },
        ZoneRulesTestCase {
            description: "a zone read from the data may be a region name",
            query: "SELECT FORMAT_TIMESTAMP('%H', TIMESTAMP '2026-11-02 00:00:00+00', CAST(x1 AS STRING)) AS r FROM input",
            expected_constructs: &["fn:FORMAT_TIMESTAMP"],
        },
        ZoneRulesTestCase {
            description: "text read from the data as a TIMESTAMP may end with a region name",
            query: "SELECT CAST(CAST(x1 AS STRING) AS TIMESTAMP) AS r FROM input",
            expected_constructs: &["node:cast"],
        },
        ZoneRulesTestCase {
            description: "UTC, and the names linked to it, are always at offset zero",
            query: "SELECT DATETIME(TIMESTAMP '2026-11-02 00:00:00+00', 'UTC') AS r, TIMESTAMP('2026-11-02 00:00:00', 'Etc/GMT') AS s FROM input",
            expected_constructs: &[],
        },
        ZoneRulesTestCase {
            description: "a fixed offset reads no region's rules",
            query: "SELECT DATETIME(TIMESTAMP '2026-11-02 00:00:00+00', '-05:00') AS r FROM input",
            expected_constructs: &[],
        },
        ZoneRulesTestCase {
            description: "a quoted name that spells a call reading a region is no zone",
            query: "SELECT 1 AS `timezone('America/Havana'` FROM input",
            expected_constructs: &[],
        },
        ZoneRulesTestCase {
            description: "a string that spells the lookup of zone names is no zone",
            query: "SELECT 'SELECT name FROM pg_timezone_names()' AS s FROM input",
            expected_constructs: &[],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        let constructs: Vec<&str> = converted
            .provenance
            .divergences
            .get("zone_rules")
            .map(|constructs| constructs.iter().map(String::as_str).collect())
            .unwrap_or_default();

        assert_eq!(
            constructs, test_case.expected_constructs,
            "{}: {}",
            test_case.description, converted.sql
        );
    }
}

#[test]
fn given_a_time_series_when_gap_filled_then_buckets_and_fills_are_bigquerys() {
    let test_cases = [
        ConvertTestCase {
            description: "hourly buckets count from BigQuery's default origin, its microseconds folded",
            query: "SELECT * FROM GAP_FILL(TABLE input, 't', INTERVAL 1 HOUR, value_columns => [('f', 'locf')]) ORDER BY t",
            expected_select: "(epoch_us(\"gap_low\") - -631152000000000) // 3600000000",
        },
        ConvertTestCase {
            description: "a FLOAT64 interpolates as std::lerp does, and toward an infinite or NaN end as that end's limit",
            query: "SELECT * FROM GAP_FILL(TABLE input, 't', INTERVAL 1 HOUR, partitioning_columns => ['p'], value_columns => [('f', 'linear')]) ORDER BY t",
            expected_select: "WHEN NOT (isfinite(\"gap_a0\") AND isfinite(\"gap_b0\")) OR",
        },
    ];
    for test_case in test_cases {
        let sql = format!("{SERIES_FIXTURE}{}", test_case.query);
        let converted = analyze(&sql).unwrap_or_else(|refusal| {
            panic!("{}: refused: {}", test_case.description, refusal.reason)
        });
        assert!(
            converted.sql.contains(test_case.expected_select),
            "{}: {}",
            test_case.description,
            converted.sql
        );
    }
}

#[test]
fn given_a_gap_fill_no_rule_proves_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "interpolating a STRING, which BigQuery rejects",
            query: "SELECT * FROM GAP_FILL(TABLE input, 't', INTERVAL 1 HOUR, value_columns => [('s', 'linear')]) ORDER BY t",
            expected_construct: "fn:GAP_FILL",
            expected_reason: "of this type this way",
        },
        RefuseTestCase {
            description: "a column used as both partition and value, which BigQuery rejects",
            query: "SELECT * FROM GAP_FILL(TABLE input, 't', INTERVAL 1 HOUR, partitioning_columns => ['p'], value_columns => [('p', 'locf')]) ORDER BY t",
            expected_construct: "fn:GAP_FILL",
            expected_reason: "more than once",
        },
        RefuseTestCase {
            description: "keeping NULL values, which no rule fills",
            query: "SELECT * FROM GAP_FILL(TABLE input, 't', INTERVAL 1 HOUR, value_columns => [('f', 'locf')], ignore_null_values => FALSE) ORDER BY t",
            expected_construct: "fn:GAP_FILL",
            expected_reason: "ignores NULL values",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze(&format!("{SERIES_FIXTURE}{}", test_case.query))
            .expect_err(test_case.description);
        assert_eq!(
            refusal
                .construct
                .map(|construct| construct.key())
                .as_deref(),
            Some(test_case.expected_construct),
            "{}",
            test_case.description
        );
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refusal.reason
        );
    }
}
