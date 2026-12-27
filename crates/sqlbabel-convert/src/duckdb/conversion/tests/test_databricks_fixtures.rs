//! Databricks conversion of positional DuckDB rows.

use sqlbabel_blocks::aggregates::main::guarded_percentile::guarded_percentile;
use sqlbabel_blocks::aggregates::main::higher_moment::higher_moment;
use sqlbabel_blocks::aggregates::main::list_median::list_median;
use sqlbabel_blocks::blocks::main::text_to_number::text_to_number;
use sqlbabel_blocks::blocks::models::{NumberText, TextFailure};
use sqlbabel_blocks::floats::main::pair_moments::pair_moments;
use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::spatial::main::cell_index::cell_index;
use sqlbabel_blocks::spatial::main::decoded::decoded;
use sqlbabel_blocks::spatial::main::geohash::geohash;
use sqlbabel_blocks::spatial::main::geohash_axis::geohash_axis;
use sqlbabel_blocks::spatial::main::valid::valid;
use sqlbabel_blocks::text::main::character_edit_distance::character_edit_distance;
use sqlbabel_blocks::text::main::character_similarity::character_similarity;
use sqlbabel_blocks::text::main::soundex::soundex;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::analysis::main::analyze_databricks_setup::analyze_databricks_setup;
use crate::duckdb::conversion::tests::test_types::{
    ConvertTestCase, MetricTestCase, PairMomentTestCase, RefuseTestCase, ReturningTestCase,
};

#[test]
fn given_guarded_readers_when_converting_then_require_complete_formulas() {
    let guard = raised("Outside the supported derived shape domain");
    let lat = geohash("\"g\"", 20, &geohash_axis(2, 180, "0.5"), ("NULL", &guard));
    let hash = format!("WITH t AS (SELECT 'ezs42' AS g) SELECT {lat} AS r FROM t");
    let rows =
        "WITH t AS (SELECT 'a' AS g, 1::DECIMAL(38,0) AS x UNION ALL SELECT 'a', 4::DECIMAL(38,0))";
    let median = list_median(
        "\"x\"",
        (
            "DECIMAL(38,3)",
            Some("20000000000000000000000000000000000"),
            Some(3),
        ),
        " OVER (PARTITION BY \"g\")",
        &ProvenanceLog::default(),
    );
    let median = format!("{rows} SELECT {median} AS r FROM t");
    let fourth = format!(
        "{rows} SELECT {} AS r FROM t",
        higher_moment("KURTOSIS", "\"x\"", true).0
    );
    let skew = format!(
        "{rows} SELECT {} AS r FROM t",
        higher_moment("SKEW", "\"x\"", true).0
    );
    let test_cases = [
        MetricTestCase {
            description: "latitude starts on the second bit",
            setup: None,
            query: hash.clone(),
            expected_sql: Some("SEQUENCE(2, LENGTH(bits), 2)"),
        },
        MetricTestCase {
            description: "a different offset is not a midpoint",
            setup: None,
            query: hash.replace("0.5 /", "0.25 /"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "integer midpoints stay exact",
            setup: None,
            query: median.clone(),
            expected_sql: Some("MEDIAN(CAST(`x` AS DOUBLE)) OVER (PARTITION BY `g`)"),
        },
        MetricTestCase {
            description: "a filtered partition cannot use the full median",
            setup: None,
            query: median.replace("IS NOT NULL", "IS NULL"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "fixed kurtosis keeps twelve fractional digits",
            setup: None,
            query: fourth.clone(),
            expected_sql: Some("AS DECIMAL(38,12)"),
        },
        MetricTestCase {
            description: "a different variance grid must refuse",
            setup: None,
            query: fourth.replace("250000", "250001"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "skew uses the signed third moment",
            setup: None,
            query: skew,
            expected_sql: Some("s + z * z * z)"),
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks(&test_case.query);
        assert_eq!(
            result
                .as_ref()
                .ok()
                .map(|c| c.sql.contains(test_case.expected_sql.unwrap_or_default())),
            test_case.expected_sql.map(|_| true),
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_tolerant_decimals_when_converting_then_keep_rounding_and_failure_policy() {
    let target = SnowflakeType::Number {
        precision: 6,
        scale: 2,
    };
    let parse = text_to_number(
        "\"v\"",
        NumberText::Typed(target, TextFailure::Null),
        &ProvenanceLog::default(),
    )
    .expect("a six-digit decimal with two fractional digits is a valid target");
    let query = format!(
        "WITH t AS (SELECT '-1.235' AS v UNION ALL SELECT 'abc') SELECT {parse} AS r FROM t"
    );
    let test_cases = [
        MetricTestCase {
            description: "invalid text becomes null and a negative tie rounds away from zero",
            setup: None,
            query: query.clone(),
            expected_sql: Some("TRY_CAST(`v` AS DECIMAL(6,2))"),
        },
        MetricTestCase {
            description: "an exponent without a mantissa reads as zero, not through a tolerant cast",
            setup: None,
            query: query.replace("abc", "e2"),
            expected_sql: Some("WHEN `v` = 'e2' THEN CAST('0.00' AS DECIMAL(6,2))"),
        },
        MetricTestCase {
            description: "a non-null failure branch is not a tolerant cast",
            setup: None,
            query: query.replace("ELSE NULL END", "ELSE 1 END"),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks(&test_case.query);
        assert_eq!(
            result
                .as_ref()
                .ok()
                .map(|c| c.sql.contains(test_case.expected_sql.unwrap_or_default())),
            test_case.expected_sql.map(|_| true),
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_exponent_text_when_converting_then_require_room_for_the_mantissa() {
    let query = |precision, text: &str| {
        let target = SnowflakeType::Number {
            precision,
            scale: 2,
        };
        let parse = text_to_number(
            "\"v\"",
            NumberText::Typed(target, TextFailure::Null),
            &ProvenanceLog::default(),
        )
        .expect("scale fits the target precision");
        format!("WITH t AS (SELECT '{text}' AS v) SELECT {parse} AS r FROM t")
    };
    let test_cases = [
        MetricTestCase {
            description: "the whole mantissa overflows before scaling",
            setup: None,
            query: query(2, "1e-1"),
            expected_sql: Some("WHEN `v` = '1e-1' THEN CAST(NULL AS DECIMAL(2,2))"),
        },
        MetricTestCase {
            description: "negative mantissas need the same space",
            setup: None,
            query: query(2, "-1E-1"),
            expected_sql: Some("WHEN `v` = '-1E-1' THEN CAST(NULL AS DECIMAL(2,2))"),
        },
        MetricTestCase {
            description: "a plain fraction needs no whole digits",
            setup: None,
            query: query(2, "0.1"),
            expected_sql: Some("TRY_CAST(`v` AS DECIMAL(2,2))"),
        },
        MetricTestCase {
            description: "one whole digit fits the mantissa",
            setup: None,
            query: query(3, "1e-1"),
            expected_sql: Some("TRY_CAST(`v` AS DECIMAL(3,2))"),
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks(&test_case.query);
        assert_eq!(
            result
                .as_ref()
                .ok()
                .map(|c| c.sql.contains(test_case.expected_sql.unwrap_or_default())),
            test_case.expected_sql.map(|_| true),
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_event_counts_when_converting_then_require_unique_partition_positions() {
    let rows = "WITH t AS (SELECT 'a' AS p, 1::DECIMAL(38,0) AS o, NULL::DECIMAL(38,0) AS x UNION ALL SELECT 'b', 1::DECIMAL(38,0), 3::DECIMAL(38,0))";
    let frame = "OVER (PARTITION BY \"p\" ORDER BY \"o\" ASC NULLS LAST ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW)";
    let changes = format!(
        "{rows} SELECT CAST(list_transform([list(\"x\") {frame}], lambda events: len(list_filter(range(2, len(events)+1), lambda i: events[i] <> events[i-1])))[1] AS DECIMAL(18,0)) AS r FROM t"
    );
    let test_cases = [
        MetricTestCase {
            description: "a null event occupies a position even when its value is absent",
            setup: None,
            query: changes.clone(),
            expected_sql: Some("COLLECT_LIST(NAMED_STRUCT('pos', `o`, 'v', `x`))"),
        },
        MetricTestCase {
            description: "equal positions in one partition do not determine the preceding event",
            setup: None,
            query: changes.replace("'b'", "'a'"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a filtered count keeps the cumulative frame",
            setup: None,
            query: format!(
                "{rows} SELECT CAST(count(*) FILTER (WHERE (\"x\" > CAST(2 AS DECIMAL(1,0)))) {frame} AS DECIMAL(18,0)) AS r FROM t"
            ),
            expected_sql: Some(
                "COUNT_IF(`x` > 2) OVER (PARTITION BY `p` ORDER BY `o` ASC NULLS LAST ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW)",
            ),
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks(&test_case.query);
        assert_eq!(
            result
                .as_ref()
                .ok()
                .map(|c| c.sql.contains(test_case.expected_sql.unwrap_or_default())),
            test_case.expected_sql.map(|_| true),
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_wide_shifts_when_converting_then_preserve_the_sign_and_width() {
    let shift = "WITH t AS (SELECT CAST(-2 AS DECIMAL(38,0)) AS x) SELECT CAST(((CAST(\"x\" AS HUGEINT) >> CAST(CAST(127 AS DECIMAL(3,0)) AS HUGEINT)) & 1) AS DECIMAL(38,0)) AS r FROM t";
    let bytes = "WITH t AS (SELECT unhex('0FF0') AS x) SELECT list_transform([\"x\"], lambda b: CASE WHEN octet_length(b) = 0 THEN b ELSE (b::BIT >> 4)::BLOB END)[1] AS r FROM t";
    let test_cases = [
        MetricTestCase {
            description: "position 127 is the sign bit, not a wrapped shift count",
            setup: None,
            query: shift.to_owned(),
            expected_sql: Some("WHEN 127 >= 63 THEN SHIFTRIGHT(CAST(`x` AS BIGINT), 63)"),
        },
        MetricTestCase {
            description: "a value wider than BIGINT cannot use sign extension from bit 63",
            setup: None,
            query: shift.replace("-2", "9223372036854775808"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "pad the high nibble instead of discarding leading zeros",
            setup: None,
            query: bytes.to_owned(),
            expected_sql: Some("UNHEX(LPAD(LEFT(HEX(`x`), GREATEST(0, LENGTH(HEX(`x`)) - 1))"),
        },
        MetricTestCase {
            description: "a partial nibble cannot move as a hex digit",
            setup: None,
            query: bytes.replace(">> 4", ">> 3"),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks(&test_case.query);
        assert_eq!(
            result
                .as_ref()
                .ok()
                .map(|c| c.sql.contains(test_case.expected_sql.unwrap_or_default())),
            test_case.expected_sql.map(|_| true),
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_cell_validation_when_converting_then_require_the_pentagon_check() {
    let check = decoded(&cell_index("\"id\"", None), &valid());
    let query = format!("WITH t AS (SELECT '89283082803ffff' AS id) SELECT {check} AS ok FROM t");
    let test_cases = [
        MetricTestCase {
            description: "check the entire index including unused digits",
            setup: None,
            query: query.clone(),
            expected_sql: Some("TRANSFORM(ARRAY(CASE WHEN `id` IS NULL THEN NULL"),
        },
        MetricTestCase {
            description: "a different deleted direction changes which cells are valid",
            setup: None,
            query: query.replace("^0*1", "^0*2"),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks(&test_case.query);
        assert_eq!(
            result
                .as_ref()
                .ok()
                .map(|c| c.sql.contains(test_case.expected_sql.unwrap_or_default())),
            test_case.expected_sql.map(|_| true),
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_decimal_ranks_when_converting_then_select_an_existing_value() {
    let rows = "WITH t AS (SELECT 'a' AS g, CAST(1.25 AS DECIMAL(10,2)) AS x UNION ALL SELECT 'b', CAST(NULL AS DECIMAL(10,2)))";
    let grouped = format!(
        "{rows} SELECT CAST(quantile_disc(x, 0.25) AS DECIMAL(10,2)) AS q FROM t GROUP BY g"
    );
    let window = format!(
        "{rows} SELECT CAST(quantile_disc(x, 0.5) OVER (PARTITION BY g) AS DECIMAL(10,2)) AS q FROM t"
    );
    let test_cases = [
        MetricTestCase {
            description: "select the ceiling rank without converting the values to doubles",
            setup: None,
            query: grouped.clone(),
            expected_sql: Some(
                "GET(v, GREATEST(0, CEIL(ARRAY_SIZE(v) * CAST('0.25' AS DOUBLE)) - 1))",
            ),
        },
        MetricTestCase {
            description: "collect only the current partition before sorting",
            setup: None,
            query: window.clone(),
            expected_sql: Some("SORT_ARRAY(COLLECT_LIST(`x`) OVER (PARTITION BY `g`), true)"),
        },
        MetricTestCase {
            description: "a fractional rounding error can change the rank",
            setup: None,
            query: grouped.replace("0.25", "0.28"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "an ordered window can end before the partition does",
            setup: None,
            query: window.replace("PARTITION BY g", "PARTITION BY g ORDER BY x"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "the outer cast must not change the scale",
            setup: None,
            query: window.replace("DECIMAL(10,2)) AS q", "DECIMAL(10,1)) AS q"),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks(&test_case.query);
        assert_eq!(
            result
                .as_ref()
                .ok()
                .map(|c| c.sql.contains(test_case.expected_sql.unwrap_or_default())),
            test_case.expected_sql.map(|_| true),
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_guarded_sketches_when_converting_then_preserve_bounds_and_set_membership() {
    let rows = r#"WITH t AS (SELECT 'a' AS g, 2::DECIMAL(38,0) AS x UNION ALL SELECT 'b', NULL::DECIMAL(38,0))"#;
    let quantile = guarded_percentile("CAST(\"x\" AS DOUBLE)", " OVER (PARTITION BY \"g\")", 250);
    let percentile = format!("{rows} SELECT {quantile} AS q FROM t");
    let median = guarded_percentile("CAST(\"x\" AS DOUBLE)", "", 500);
    let error = r#"CAST(CAST('MINHASH similarity requires equal or disjoint nonempty sets' AS INTEGER) AS "NULL")"#;
    let similarity = format!(
        "{rows} SELECT CASE WHEN n < 2 OR empty THEN {error} WHEN has_null THEN 0.0::DOUBLE WHEN len(sets)=1 THEN 1.0::DOUBLE WHEN len(sets)=2 AND NOT list_has_any(sets[1],sets[2]) THEN 0.0::DOUBLE ELSE {error} END AS r FROM (SELECT count(__mh_state) AS n, bool_or(__mh_state IS NULL) AS has_null, bool_or(len(__mh_state)=0) AS empty, list(DISTINCT __mh_state) AS sets FROM (SELECT g AS g, list_sort(list_distinct(list(row(x,g)))) AS __mh_state FROM t GROUP BY 1) AS groups_in)"
    );
    let test_cases = [
        MetricTestCase {
            description: "the midpoint is 1, while interpolation through thousandths gives 0.984375",
            setup: None,
            query: format!(
                "WITH t AS (SELECT CAST(-100000000000000 AS DECIMAL(38,0)) AS x UNION ALL SELECT CAST(100000000000002 AS DECIMAL(38,0))) SELECT {median} AS m FROM t"
            ),
            expected_sql: Some("(xs[(SIZE(xs) - 1) DIV 2] + xs[SIZE(xs) DIV 2]) / 2D"),
        },
        MetricTestCase {
            description: "preserve the full partition",
            setup: None,
            query: percentile.clone(),
            expected_sql: Some("COLLECT_LIST(CAST(`x` AS DOUBLE)) OVER (PARTITION BY `g`)"),
        },
        MetricTestCase {
            description: "preserve the integer position",
            setup: None,
            query: percentile.clone(),
            expected_sql: Some("(SIZE(xs) - 1) * 250"),
        },
        MetricTestCase {
            description: "a seventh observation would compress the sketch",
            setup: None,
            query: percentile.replace("> 6", "> 7"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "changing the interpolation divisor is not equivalent",
            setup: None,
            query: percentile.replace("/ 1000.0", "/ 100.0"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "retain NULL fields and tuple order",
            setup: None,
            query: similarity.clone(),
            expected_sql: Some("NAMED_STRUCT('v0', `x`, 'v1', `g`)"),
        },
        MetricTestCase {
            description: "require disjoint states",
            setup: None,
            query: similarity.replace("NOT list_has_any", "list_has_any"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "do not discard an additional filter",
            setup: None,
            query: similarity.replace("GROUP BY 1", "GROUP BY 1 HAVING count(*) > 1"),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks(&test_case.query);
        assert_eq!(
            result.as_ref().ok().map(|c| c
                .sql
                .contains(test_case.expected_sql.unwrap_or_default())
                && c.sql.contains("RAISE_ERROR")),
            test_case.expected_sql.map(|_| true),
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_distribution_metrics_when_converting_then_keep_the_population_and_fences() {
    let rows = r#"SELECT CAST(1 AS DECIMAL(12,2)) AS "x" UNION ALL SELECT CAST(NULL AS DECIMAL(12,2)) UNION ALL SELECT CAST(NULL AS DECIMAL(12,2))"#;
    let setup = format!(r#"CREATE TEMPORARY TABLE "samples" AS {rows}"#);
    let input = r#"(SELECT "samples"."x" AS "x" FROM "samples") AS metric_input(v)"#;
    let prefix = format!(r#"WITH "src" AS ({rows}) SELECT "#);
    let duplicate = format!(
        r#"{prefix}(SELECT CAST(COUNT(*) AS DECIMAL(18,0)) FROM (SELECT v FROM {input} GROUP BY v HAVING COUNT(*) > 1)) AS "r""#
    );
    let outlier = format!(
        r#"{prefix}(SELECT CAST(count(CASE WHEN n >= 100 AND (v NOT BETWEEN q1 - 3 * (q2 - q1) AND q3 + 3 * (q3 - q2)) THEN 1 END) AS DECIMAL(13,0)) FROM (SELECT v, count(v) OVER () AS n, quantile_cont(v, 0.25) OVER () AS q1, median(v) OVER () AS q2, quantile_cont(v, 0.75) OVER () AS q3 FROM (SELECT CAST((v - min(v) OVER ()) * 100 AS DOUBLE) AS v FROM {input}) AS observations) AS measured_rows) AS "r""#
    );
    let test_cases = [
        MetricTestCase {
            description: "duplicate groups include repeated NULL",
            setup: Some(setup.clone()),
            query: duplicate.clone(),
            expected_sql: Some("GROUP BY v HAVING COUNT(*) > 1) AS repeated"),
        },
        MetricTestCase {
            description: "a different count discards NULL",
            setup: Some(setup.clone()),
            query: duplicate.replace("HAVING COUNT(*)", "HAVING COUNT(v)"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "preserve continuous quartiles and median",
            setup: Some(setup.clone()),
            query: outlier.clone(),
            expected_sql: Some(
                "PERCENTILE(v, 0.25) OVER () AS q1, PERCENTILE(v, 0.5) OVER () AS q2, PERCENTILE(v, 0.75) OVER () AS q3",
            ),
        },
        MetricTestCase {
            description: "the hundredth observation enables the test",
            setup: Some(setup.clone()),
            query: outlier.replace("n >= 100", "n > 100"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "the upper fence uses the upper half spread",
            setup: Some(setup),
            query: outlier.replace("q3 - q2", "q2 - q1"),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let converted = analyze_databricks_setup(
            test_case.setup.as_deref().unwrap_or_default(),
            &test_case.query,
        );
        assert_eq!(
            converted.as_ref().ok().map(|c| c.setup.is_empty()
                && c.sql.contains(test_case.expected_sql.unwrap_or_default())),
            test_case.expected_sql.map(|_| true),
            "{}: {converted:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_temporary_metric_when_converting_then_bind_the_exact_rows() {
    let rows = r#"SELECT 'aa' AS "code" UNION ALL SELECT 'a' UNION ALL SELECT 'a' UNION ALL SELECT CAST(NULL AS VARCHAR)"#;
    let setup = format!(r#"CREATE TEMPORARY TABLE "codes" AS {rows}"#);
    let query = format!(
        r#"WITH "src" AS ({rows}) SELECT (SELECT CAST(COUNT(CASE WHEN NOT regexp_full_match(v, '[a-z]{{2}}') THEN 1 END) / NULLIF(COUNT(*), 0) * 100 AS DOUBLE) FROM (SELECT "codes"."code" AS "code" FROM "codes") AS metric_input(v)) AS "rate""#
    );
    let rate = Some(
        "SELECT CAST(COUNT(CASE WHEN `code` IN ('a') THEN 1 END) AS DOUBLE) / NULLIF(COUNT(*), 0) * 100 AS `rate` FROM `src`",
    );
    let test_cases = [
        MetricTestCase {
            description: "a valid format may still have an excluded prefix",
            setup: Some(setup.clone()),
            query: query.replace(" THEN 1", " OR left(upper(v), 2) IN ('AA','BB') THEN 1"),
            expected_sql: Some(
                "SELECT CAST(COUNT(CASE WHEN (`code` IN ('a') OR `code` IN ('aa')) THEN 1 END) AS DOUBLE) / NULLIF(COUNT(*), 0) * 100 AS `rate` FROM `src`",
            ),
        },
        MetricTestCase {
            description: "a NULL prefix candidate changes the predicate",
            setup: Some(setup.clone()),
            query: query.replace(" THEN 1", " OR left(upper(v), 2) IN ('AA',NULL) THEN 1"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "duplicates count twice and NULL still contributes to the denominator",
            setup: Some(setup.clone()),
            query: query.clone(),
            expected_sql: rate,
        },
        MetricTestCase {
            description: "a directly referenced CTE needs no setup",
            setup: None,
            query: query.replace("\"codes\"", "\"src\""),
            expected_sql: rate,
        },
        MetricTestCase {
            description: "missing setup cannot bind the physical source",
            setup: None,
            query: query.clone(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "refuse permanent writes",
            setup: Some(setup.replace("TEMPORARY ", "")),
            query: query.clone(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "different source values",
            setup: Some(setup.replace("'aa'", "'ab'")),
            query: query.clone(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "an extra statement cannot disappear",
            setup: Some(format!("{setup}; SELECT 1")),
            query: query.clone(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a changed denominator must not match",
            setup: Some(setup.clone()),
            query: query.replace("COUNT(*)", "COUNT(v)"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "filtering the projection changes the population",
            setup: Some(setup.clone()),
            query: query.replace("metric_input(v)", "metric_input(v) WHERE v IS NOT NULL"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "reject repetition beyond the source engine limit",
            setup: Some(setup.clone()),
            query: query.replace("{2}", "{1001}"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a lazy optional atom cannot take another quantifier",
            setup: Some(setup.clone()),
            query: query.replace("[a-z]{2}", "a???"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a lazy star cannot take another quantifier",
            setup: Some(setup.clone()),
            query: query.replace("[a-z]{2}", "a*??"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a lazy plus cannot take another quantifier",
            setup: Some(setup.clone()),
            query: query.replace("[a-z]{2}", "a+??"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a lazy counted atom cannot take another quantifier",
            setup: Some(setup.clone()),
            query: query.replace("[a-z]{2}", "a{1}??"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "do not fold recursive relations",
            setup: Some(setup.clone()),
            query: query.replace("WITH ", "WITH RECURSIVE "),
            expected_sql: None,
        },
        MetricTestCase {
            description: "do not assume shared regexp flags",
            setup: Some(setup),
            query: query.replace("[a-z]", "(?i)[a-z]"),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let converted = test_case.setup.as_deref().map_or_else(
            || analyze_databricks(&test_case.query),
            |setup| analyze_databricks_setup(setup, &test_case.query),
        );
        assert_eq!(
            converted.as_ref().ok().map(|c| c.setup.is_empty()
                && c.sql.ends_with(test_case.expected_sql.unwrap_or_default())),
            test_case.expected_sql.map(|_| true),
            "{}: {converted:?}",
            test_case.description
        );
    }
}

#[test]
fn given_ordered_statistics_when_converting_then_preserve_the_sample_and_rounding() {
    let rows = r#"SELECT CAST(1 AS DECIMAL(1,0)) AS "seq", CAST(4 AS DECIMAL(12,2)) AS "a", CAST(2 AS DECIMAL(12,2)) AS "b" UNION ALL SELECT CAST(2 AS DECIMAL(1,0)), CAST(NULL AS DECIMAL(12,2)), CAST(0 AS DECIMAL(12,2))"#;
    let pair = r#"(SELECT "t"."a" AS "a", "t"."b" AS "b" FROM "t") AS pairs(prediction, actual) WHERE prediction IS NOT NULL AND actual IS NOT NULL"#;
    let source = r#"(SELECT "t"."b" AS "b" FROM "t") AS metric_input(v)"#;
    let measured = |sql: &str| {
        format!(
            r#"WITH "t" AS ({rows}) SELECT (SELECT round(x, CASE WHEN x = 0 THEN 9 ELSE greatest(9, 9 - CAST(floor(log10(abs(x))) AS INTEGER)) END) FROM ({sql}) AS measured(x)) AS "result""#
        )
    };
    let error = measured(&format!(
        "SELECT 100 * avg(abs((actual - prediction) / nullif(actual, 0))) FROM {pair}"
    ));
    let outliers = measured(&format!(
        "SELECT 100 * count(CASE WHEN n >= 100 AND (spread > 0 AND abs(v - center) > 4.5 * spread) THEN 1 END) / nullif(count(*), 0) FROM (SELECT v, count(v) OVER () AS n, avg(v) OVER () AS center, stddev_samp(v) OVER () AS spread FROM (SELECT CAST((v - min(v) OVER ()) * 100 AS DOUBLE) AS v FROM {source}) AS observations) AS measured_rows"
    ));
    let test_cases = [
        MetricTestCase {
            description: "exclude zero actuals only from the relative error average",
            setup: None,
            query: error.clone(),
            expected_sql: Some(
                "ABS(CAST(actual - prediction AS DOUBLE) / NULLIF(CAST(actual AS DOUBLE), 0))",
            ),
        },
        MetricTestCase {
            description: "changing pair eligibility must not match",
            setup: None,
            query: error.replace("AND actual IS NOT NULL", "OR actual IS NOT NULL"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a tied order key cannot restore input order",
            setup: None,
            query: error.replace("CAST(2 AS DECIMAL(1,0))", "CAST(1 AS DECIMAL(1,0))"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "the minimum sample ignores NULLs but the denominator includes them",
            setup: None,
            query: outliers.clone(),
            expected_sql: Some(
                "ARRAY_SIZE(observations) >= 100 AND spread > 0 THEN ARRAY_SIZE(FILTER(observations, v -> ABS(v - center) > 4.5 * spread)) ELSE 0 END) / total",
            ),
        },
        MetricTestCase {
            description: "different threshold",
            setup: None,
            query: outliers.replace(">= 100", "> 100"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "different rounding below one",
            setup: None,
            query: outliers.replace("9 - CAST", "8 - CAST"),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let converted = analyze_databricks(&test_case.query);
        assert_eq!(
            converted
                .as_ref()
                .ok()
                .map(|c| c.sql.contains(test_case.expected_sql.unwrap_or_default())),
            test_case.expected_sql.map(|_| true),
            "{}: {converted:?}",
            test_case.description
        );
    }
}

#[test]
fn given_folded_similarity_when_converting_then_respect_the_recorded_alphabet() {
    let formula = character_similarity("\"a\"", "\"b\"", &ProvenanceLog::default());
    let (formula, ids) = identify_raises(&formula);
    let test_cases = [
        ReturningTestCase {
            description: "fold accented letters before scoring",
            statement: "'É' AS a, 'é' AS b",
            expected_sql: Some(
                "WITH `t` AS (SELECT 'É' AS `a`, 'é' AS `b`) SELECT CASE WHEN `a` IS NOT NULL AND `b` IS NOT NULL THEN COALESCE(CASE `a` WHEN 'É' THEN CASE `b` WHEN 'é' THEN CAST(100 AS DECIMAL(4,0)) ELSE CAST(NULL AS DECIMAL(4,0)) END END, CASE \
                 WHEN `a` = '' OR `b` = '' THEN CAST(0 AS DECIMAL(4,0)) \
                 WHEN EXISTS(SPLIT(CONCAT(`a`, `b`), ''), c -> OCTET_LENGTH(c) > 1 AND INSTR('ÇçÉéËëÑñØøÚúÜüĘęŚśŽžß', c) = 0 AND (LOWER(c) <> c OR UPPER(c) <> c)) THEN RAISE_ERROR('text_similarity#{id}: a cased letter outside the recorded alphabet') \
                 WHEN SIZE(ARRAY_DISTINCT(SPLIT(LOWER(CONCAT(`a`, `b`)), ''))) > 127 THEN RAISE_ERROR('text_similarity#{id}: texts with more than 127 distinct characters') \
                 ELSE RAISE_ERROR('text_similarity#{id}: pair outside the recorded alphabet') END) END AS `r` FROM `t`",
            ),
        },
        ReturningTestCase {
            description: "an unrecorded cased letter reaches the original guard",
            statement: "'Ω' AS a, 'ω' AS b",
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let query = format!(
            "WITH t AS (SELECT {}) SELECT {formula} AS r FROM t",
            test_case.statement
        );
        assert_eq!(
            analyze_databricks(&query).ok().map(|r| r.sql),
            test_case
                .expected_sql
                .map(|sql| sql.replace("{id}", &ids[0])),
            "{}",
            test_case.description
        );
        assert!(
            analyze_databricks(&query.replace("floor(", "ceil(")).is_err(),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_character_distance_when_converting_then_check_the_whole_recurrence() {
    let distance = character_edit_distance("\"s\"", "'a'", &ProvenanceLog::default());
    let test_cases = [
        ReturningTestCase {
            description: "one substitution even though the input uses two bytes",
            statement: "{distance}",
            expected_sql: Some(
                "WITH `t` AS (SELECT 'é' AS `s`, CAST('2' AS INT) AS `m`) SELECT CAST(LEVENSHTEIN(`s`, 'a') AS DECIMAL(9,0)) AS `r` FROM `t`",
            ),
        },
        ReturningTestCase {
            description: "null operands must not be skipped by least and greatest",
            statement: "list_transform([row({distance}, \"m\")], lambda p: CASE WHEN p[1] IS NOT NULL AND p[2] IS NOT NULL THEN least(p[1], greatest(0, p[2])) END)[1]",
            expected_sql: Some(
                "WITH `t` AS (SELECT 'é' AS `s`, CAST('2' AS INT) AS `m`) SELECT CAST(CASE WHEN `s` IS NOT NULL AND 'a' IS NOT NULL AND `m` IS NOT NULL THEN LEAST(LEVENSHTEIN(`s`, 'a'), GREATEST(0, `m`)) END AS DECIMAL(9,0)) AS `r` FROM `t`",
            ),
        },
    ];
    for test_case in test_cases {
        let query = format!(
            "WITH t AS (SELECT 'é' AS s, 2 AS m) SELECT CAST({} AS DECIMAL(9,0)) AS r FROM t",
            test_case.statement.replace("{distance}", &distance)
        );
        assert_eq!(
            analyze_databricks(&query).ok().map(|r| r.sql).as_deref(),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
        assert!(
            analyze_databricks(&query.replace("row[j] + 1", "row[j] + 2")).is_err(),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_known_text_when_normalizing_then_follow_duckdbs_unicode_tables() {
    let test_cases = [ConvertTestCase {
        description: "known text normalizes by DuckDB's Unicode 15.1 tables: characters Unicode added since neither compose nor decompose nor strip as marks",
        query: "SELECT nfc_normalize('e\u{301}\u{105D2}\u{307}') AS a, strip_accents('\u{105C9}') AS b, strip_accents('a\u{1ACF}e\u{301}') AS c",
        expected_sql: "SELECT CASE 'e\u{301}\u{105D2}\u{307}' WHEN 'e\u{301}\u{105D2}\u{307}' THEN '\u{e9}\u{105D2}\u{307}' END AS `a`, CASE '\u{105C9}' WHEN '\u{105C9}' THEN '\u{105C9}' END AS `b`, CASE 'a\u{1ACF}e\u{301}' WHEN 'a\u{1ACF}e\u{301}' THEN 'a\u{1ACF}e' END AS `c`",
    }];
    for test_case in test_cases {
        let converted = analyze_databricks(test_case.query).expect("query converts");
        assert_eq!(
            converted.sql, test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_phonetic_keys_when_converting_then_preserve_the_initial_run() {
    let test_cases = [
        ReturningTestCase {
            description: "ordinary Soundex merges the initial pair",
            statement: "SOUNDEX",
            expected_sql: Some(
                "WITH `t` AS (SELECT 'Pfister' AS `s`) SELECT CASE `s` WHEN 'Pfister' THEN 'P236' END AS `r` FROM `t`",
            ),
        },
        ReturningTestCase {
            description: "P123 starts a fresh run after the initial",
            statement: "SOUNDEX_P123",
            expected_sql: Some(
                "WITH `t` AS (SELECT 'Pfister' AS `s`) SELECT CASE `s` WHEN 'Pfister' THEN 'P123' END AS `r` FROM `t`",
            ),
        },
    ];
    for test_case in test_cases {
        let key = soundex(test_case.statement, "\"s\"");
        let query = format!("WITH t AS (SELECT 'Pfister' AS s) SELECT {key} AS r FROM t");
        let converted = analyze_databricks(&query);
        assert_eq!(
            converted.ok().map(|r| r.sql).as_deref(),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
        assert!(
            analyze_databricks(&query.replace("Pfister", "Émile")).is_err(),
            "{}",
            test_case.description
        );
        assert!(
            analyze_databricks(&query.replace("i > 1", "i > 2")).is_err(),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_exact_variance_when_converting_then_validate_the_setup_and_formula_together() {
    let query = r#"WITH t AS (SELECT CAST(4 AS DECIMAL(38,0)) AS x)
        SELECT (CASE WHEN count("x") < 1 THEN NULL ELSE CAST(CAST(sqlbabel.decimal_quotient_v2('#0123456789ab',
        CAST(CAST(CAST(count("x") AS DECIMAL(38,0)) * CAST(sum(CAST("x" AS DECIMAL(38,0)) * CAST("x" AS DECIMAL(38,0))) AS DECIMAL(38,0))
        - CAST(sum("x") AS DECIMAL(38,0)) * CAST(sum("x") AS DECIMAL(38,0)) AS DECIMAL(38,0)) AS HUGEINT),
        CAST(CAST(count("x") * count("x") AS DECIMAL(38,0)) AS HUGEINT), 6, true) AS DECIMAL(38,0)) * 0.000001 AS DECIMAL(38,6)) END) AS r FROM t"#;
    let setup = helper_statements(&[query]);
    let program = format!("{};{query}", setup.join(";"));
    let labeled = program.replace(
        "AS r FROM",
        "AS r, (CASE WHEN count(*) >= 0 THEN 'NUMBER(38,6)[SB16]' END) AS kind FROM",
    );
    assert!(analyze_databricks(&labeled).is_ok());
    assert!(analyze_databricks(&labeled.replace("NUMBER(38,6)", "NUMBER(38,10)")).is_err());
    let over = r#" OVER (PARTITION BY "g" ORDER BY "k" ASC NULLS FIRST ROWS BETWEEN 1 PRECEDING AND CURRENT ROW)"#;
    let ordered = query
        .replace("AS x)", "AS x, 'p' AS g, CAST(NULL AS DECIMAL(38,0)) AS k UNION ALL SELECT CAST(7 AS DECIMAL(38,0)), 'p', CAST(2 AS DECIMAL(38,0)))")
        .replace(r#"count("x")"#, &format!(r#"count("x"){over}"#))
        .replace(r#"sum("x")"#, &format!(r#"sum("x"){over}"#))
        .replace("0))) AS DECIMAL", &format!("0))){over} AS DECIMAL"));
    let ordered = format!("{};{ordered}", setup.join(";"));
    let frame = " OVER (PARTITION BY `g` ORDER BY `k` ASC NULLS FIRST ROWS BETWEEN 1 PRECEDING AND CURRENT ROW)";
    let actual = analyze_databricks(&ordered).expect("unique positions including one NULL");
    assert_eq!(actual.sql.matches(frame).count(), 7);
    let distinct = query
        .replace("AS x)", "AS x UNION ALL SELECT CAST(-4 AS DECIMAL(38,0)) UNION ALL SELECT CAST(4 AS DECIMAL(38,0)))")
        .replace(r#"count("x")"#, r#"count(DISTINCT "x")"#)
        .replace(r#"sum("x")"#, r#"sum(DISTINCT "x")"#)
        .replace(
            r#"sum(CAST("x" AS DECIMAL(38,0)) * CAST("x" AS DECIMAL(38,0)))"#,
            r#"list_sum(list_transform(list(DISTINCT "x"), lambda __sqlbabel_squared: CAST(__sqlbabel_squared AS DECIMAL(38,0)) * CAST(__sqlbabel_squared AS DECIMAL(38,0))))"#,
        );
    let distinct = format!("{};{distinct}", setup.join(";"));
    let actual = analyze_databricks(&distinct).expect("opposite values have equal squares");
    assert!(actual.sql.contains("AGGREGATE(COLLECT_SET(CAST(`x` AS DECIMAL(38,0))), CAST(0 AS DECIMAL(38,0)), (s, v) -> s + v * v)"));
    let test_cases = [
        MetricTestCase {
            description: "the sum of squares must also deduplicate before squaring",
            setup: None,
            query: distinct.replace("list(DISTINCT ", "list("),
            expected_sql: None,
        },
        MetricTestCase {
            description: "two NULL positions make the moving frame ambiguous",
            setup: None,
            query: ordered.replace("CAST(2 AS DECIMAL", "CAST(NULL AS DECIMAL"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "the guard and numerator cannot use different frames",
            setup: None,
            query: ordered.replacen("1 PRECEDING", "2 PRECEDING", 1),
            expected_sql: None,
        },
        MetricTestCase {
            description: "verified quotient keeps the count guard and six-place rounding",
            setup: None,
            query: program.clone(),
            expected_sql: Some(
                "WITH `t` AS (SELECT CAST(CAST('4' AS INT) AS DECIMAL(38,0)) AS `x`) SELECT CASE WHEN COUNT(`x`) < 1 THEN NULL ELSE CAST((CAST(COUNT(`x`) AS DECIMAL(38,0)) * SUM(CAST(`x` AS DECIMAL(38,0)) * CAST(`x` AS DECIMAL(38,0))) - SUM(CAST(`x` AS DECIMAL(38,0))) * SUM(CAST(`x` AS DECIMAL(38,0)))) / CAST((COUNT(`x`) * COUNT(`x`)) AS DECIMAL(38,0)) AS DECIMAL(38,6)) END AS `r` FROM `t`",
            ),
        },
        MetricTestCase {
            description: "missing schema",
            setup: None,
            query: format!("{};{query}", setup[1]),
            expected_sql: None,
        },
        MetricTestCase {
            description: "reversed definitions",
            setup: None,
            query: format!("{};{};{query}", setup[1], setup[0]),
            expected_sql: None,
        },
        MetricTestCase {
            description: "changed definition",
            setup: None,
            query: program.replace("babel_shift + 1", "babel_shift + 2"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "truncation",
            setup: None,
            query: program.replace("6, true", "6, false"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "changed guard",
            setup: None,
            query: program.replace("< 1 THEN NULL", "< 2 THEN NULL"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "overflow",
            setup: None,
            query: program.replace("CAST(4 AS", "CAST(99999999999999999999 AS"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "extra command",
            setup: None,
            query: format!("{program};SELECT 1"),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let actual = analyze_databricks(&test_case.query);
        assert_eq!(
            actual.ok().map(|result| result.sql).as_deref(),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_calendar_quotients_when_converting_then_require_both_month_ends() {
    let query = r#"WITH t AS (SELECT CAST('2024-03-31' AS DATE) AS a, CAST('2024-02-29' AS DATE) AS b)
        SELECT (CASE WHEN (day("a") = day("b") OR (last_day("a") = "a" AND last_day("b") = "b"))
        THEN CAST(((year("a") - year("b")) * 12 + month("a") - month("b")) AS DECIMAL(27,6))
        ELSE CAST(CAST(sqlbabel.decimal_quotient_v2('#0123456789ab',
        CAST((CAST(((year("a") - year("b")) * 12 + month("a") - month("b")) AS HUGEINT) * 2678400000000000
        + CAST(day("a") - day("b") AS HUGEINT) * 86400000000000 + CAST(0 AS HUGEINT) - CAST(0 AS HUGEINT)) AS HUGEINT),
        2678400000000000, 6, true) AS DECIMAL(38,0)) * 0.000001 AS DECIMAL(27,6)) END) AS r FROM t"#;
    let program = format!("{};{query}", helper_statements(&[query]).join(";"));
    let test_cases = [
        MetricTestCase {
            description: "both leap year endpoints are month ends",
            setup: None,
            query: program.clone(),
            expected_sql: Some(
                "WITH `t` AS (SELECT DATE '2024-03-31' AS `a`, DATE '2024-02-29' AS `b`) SELECT CAST(CASE WHEN DAY(`a`) = DAY(`b`) OR (LAST_DAY(`a`) = `a` AND LAST_DAY(`b`) = `b`) THEN ((YEAR(`a`) - YEAR(`b`)) * 12 + MONTH(`a`) - MONTH(`b`)) ELSE CAST((((YEAR(`a`) - YEAR(`b`)) * 12 + MONTH(`a`) - MONTH(`b`)) * 2678400L + (DAY(`a`) - DAY(`b`)) * 86400L + 0 - 0) AS DECIMAL(38,0)) / CAST(2678400 AS DECIMAL(38,0)) END AS DECIMAL(27,6)) AS `r` FROM `t`",
            ),
        },
        MetricTestCase {
            description: "one month end cannot suppress a fraction",
            setup: None,
            query: program.replace("AND last_day", "OR last_day"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "the signed numerator must use the same month as the denominator",
            setup: None,
            query: program.replacen("2678400000000000", "2678400000000001", 1),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks(&test_case.query);
        assert_eq!(
            result.ok().map(|r| r.sql).as_deref(),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_integer_quotients_when_converting_then_preserve_zero_and_null_guards() {
    let query = r#"WITH t AS (SELECT CAST(NULL AS DECIMAL(38,0)) AS a, CAST(0 AS DECIMAL(38,0)) AS b)
        SELECT CAST(CAST(sqlbabel.decimal_quotient_v2('#0123456789ab', CAST("a" AS HUGEINT), CAST("b" AS HUGEINT), 6, true) AS DECIMAL(38,0)) * 0.000001 AS DECIMAL(38,6)) AS r FROM t"#;
    let setup = helper_statements(&[query]).join(";");
    let ratio = query.replace("AS b)", "AS b, 'p' AS g)").replace(r#""b" AS HUGEINT"#, r#"list_transform([CAST(sum("a") OVER (PARTITION BY "g" ORDER BY "b" ASC NULLS LAST ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING) AS DECIMAL(38,0))], lambda zero_tested: nullif(zero_tested, 0))[1] AS HUGEINT"#);
    let ratio = format!("{setup};{ratio}");
    assert!(
        analyze_databricks(&ratio)
            .unwrap()
            .sql
            .contains("OVER (PARTITION BY `g`)")
    );
    assert!(analyze_databricks(&ratio.replace("UNBOUNDED FOLLOWING", "CURRENT ROW")).is_err());
    let guarded = query
        .replace("SELECT CAST(CAST(sqlbabel", r#"SELECT (CASE WHEN "a" IS NULL THEN NULL WHEN "b" = 0 OR "b" IS NULL THEN CAST(0 AS DECIMAL(38,6)) ELSE CAST(CAST(sqlbabel"#)
        .replace(" AS r FROM", " END) AS r FROM");
    let scaled = r#"WITH t AS (SELECT CAST(1.25 AS DECIMAL(38,10)) AS a, CAST(3 AS DECIMAL(38,0)) AS b)
        SELECT CAST(CAST(sqlbabel.decimal_quotient_v2('#0123456789ab',
        (CAST(trunc(CAST("a" AS DECIMAL(38,10))) AS HUGEINT) * 10000000000 + CAST((CAST("a" AS DECIMAL(38,10)) - trunc(CAST("a" AS DECIMAL(38,10)))) * 10000000000 AS HUGEINT)),
        CAST("b" AS HUGEINT), 2, true) AS DECIMAL(38,0)) * 0.000000000001 AS DECIMAL(38,12)) AS r FROM t"#;
    let wide = scaled
        .replace("1.25", "100000000000050000000000000.0000000000")
        .replace("CAST(3 AS", "CAST(100000000000000000000000000 AS");
    let result =
        analyze_databricks(&format!("{setup};{wide}")).expect("large divisor bounds the quotient");
    assert!(
        result
            .sql
            .contains("CAST(CONCAT(CAST(`b` AS STRING), 'E-6') AS DECIMAL(38,6))")
    );
    let test_cases = [
        MetricTestCase {
            description: "reserve twelve places before division rather than padding a six-place result",
            setup: None,
            query: scaled.to_owned(),
            expected_sql: Some(
                "WITH `t` AS (SELECT CAST(CAST('1.25' AS DECIMAL(3,2)) AS DECIMAL(38,10)) AS `a`, CAST(CAST('3' AS INT) AS DECIMAL(38,0)) AS `b`) SELECT CASE WHEN `a` IS NULL THEN NULL WHEN `b` = 0 THEN RAISE_ERROR('sqlbabel:100051#0123456789ab: Division by zero') ELSE CAST(CAST(`a` AS DECIMAL(36,10)) / CAST(`b` AS DECIMAL(38,0)) AS DECIMAL(38,12)) END AS `r` FROM `t`",
            ),
        },
        MetricTestCase {
            description: "narrowing the numerator cannot discard integral digits",
            setup: None,
            query: scaled.replace("1.25", "999999999999999999999999999.25"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "the quotient shift must agree with both operands and the result",
            setup: None,
            query: scaled.replace("2, true", "3, true"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "NULL numerator takes precedence over division by zero",
            setup: None,
            query: query.to_owned(),
            expected_sql: Some(
                "WITH `t` AS (SELECT CAST(NULL AS DECIMAL(38,0)) AS `a`, CAST(CAST('0' AS INT) AS DECIMAL(38,0)) AS `b`) SELECT CASE WHEN `a` IS NULL THEN NULL WHEN `b` = 0 THEN RAISE_ERROR('sqlbabel:100051#0123456789ab: Division by zero') ELSE CAST(CAST(`a` AS DECIMAL(38,0)) / CAST(`b` AS DECIMAL(38,0)) AS DECIMAL(38,6)) END AS `r` FROM `t`",
            ),
        },
        MetricTestCase {
            description: "a NULL divisor may return zero only under the explicit guard",
            setup: None,
            query: guarded.clone(),
            expected_sql: Some(
                "WITH `t` AS (SELECT CAST(NULL AS DECIMAL(38,0)) AS `a`, CAST(CAST('0' AS INT) AS DECIMAL(38,0)) AS `b`) SELECT CASE WHEN `a` IS NULL THEN NULL WHEN `b` = 0 OR `b` IS NULL THEN CAST(0 AS DECIMAL(38,6)) ELSE CAST(CAST(`a` AS DECIMAL(38,0)) / CAST(`b` AS DECIMAL(38,0)) AS DECIMAL(38,6)) END AS `r` FROM `t`",
            ),
        },
        MetricTestCase {
            description: "a guard on the wrong input cannot protect the divisor",
            setup: None,
            query: guarded.replace(r#""b" = 0"#, r#""a" = 0"#),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks(&format!("{setup};{}", test_case.query));
        assert_eq!(
            result.ok().map(|result| result.sql).as_deref(),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_guarded_decimal_division_when_converting_then_require_the_rounding_digit() {
    let query = r#"WITH t AS (SELECT CAST(-1.50 AS DECIMAL(10,2)) AS n)
        SELECT (CASE WHEN CAST(1 AS DECIMAL(1,0)) IS NULL OR nullif("n", 0) IS NULL THEN NULL
        WHEN nullif("n", 0) = 0 THEN CAST(CAST('Division by zero' AS INTEGER) AS "NULL")
        ELSE CAST(CAST((((CAST(CAST(1 AS DECIMAL(1,0)) AS HUGEINT) * 100000000) * 10)
        // CAST(CAST(nullif("n", 0) AS DECIMAL(38,2)) * 100 AS HUGEINT)) AS DECIMAL(38,0))
        * 0.0000001 AS DECIMAL(9,6)) END) AS r FROM t"#;
    let test_cases = [
        ReturningTestCase {
            description: "a spare digit preserves half-away rounding",
            statement: "* 100 AS",
            expected_sql: Some(
                "WITH `t` AS (SELECT CAST(CAST('-1.50' AS DECIMAL(3,2)) AS DECIMAL(10,2)) AS `n`) SELECT CASE WHEN NULLIF(CAST(`n` * 100 AS BIGINT), 0L) = 0L THEN RAISE_ERROR('Division by zero') ELSE CAST(CAST((1000000000L DIV NULLIF(CAST(`n` * 100 AS BIGINT), 0L)) AS DECIMAL(18,0)) * 0.0000001 AS DECIMAL(9,6)) END AS `r` FROM `t`",
            ),
        },
        ReturningTestCase {
            description: "a changed divisor is not the same quotient",
            statement: "* 101 AS",
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let converted = analyze_databricks(&query.replace("* 100 AS", test_case.statement));
        assert_eq!(
            converted.ok().map(|result| result.sql).as_deref(),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_guarded_scalar_inputs_when_converting_then_keep_the_transformed_values() {
    let test_cases = [
        ConvertTestCase {
            description: "an integer digit preserves the leading zero in decimal text",
            query: "SELECT CAST(0.10 AS VARCHAR) AS x",
            expected_sql: "CAST(CAST('0.10' AS DECIMAL(3,2)) AS STRING)",
        },
        ConvertTestCase {
            description: "decimal text retains the declared scale without a floating-point conversion",
            query: "WITH t AS (SELECT CAST(-0.0000000001 AS DECIMAL(38,10)) AS x UNION ALL SELECT CAST(1.50 AS DECIMAL(38,10))) SELECT CAST(x AS VARCHAR) AS r FROM t",
            expected_sql: "CAST(`x` AS STRING)",
        },
        ConvertTestCase {
            description: "token delimiters remain literal even when they form a regex range",
            query: "SELECT list_extract(list_transform([row('axb-y', 'a-z')], lambda p: list_filter(CASE WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL WHEN p[2] = '' THEN [p[1]] ELSE string_split_regex(p[1], '[' || regexp_escape(p[2]) || ']') END, lambda t: t <> ''))[1], greatest(0, CAST(1 AS BIGINT))) AS r",
            expected_sql: r"SPLIT('axb-y', r'[\x{61}\x{2D}\x{7A}]', -1)",
        },
        ConvertTestCase {
            description: "negative right lengths clamp to zero before narrowing",
            query: "SELECT list_transform([struct_pack(t := 'üx', n := CAST(-2 AS BIGINT))], lambda p: right(p['t'], (CASE WHEN p['n'] < 0 THEN 0 WHEN p['n'] > 2147483647 THEN 2147483647 ELSE p['n'] END)))[1] AS r",
            expected_sql: "RIGHT('üx', CAST(CASE WHEN",
        },
        ConvertTestCase {
            description: "binary suffixes use byte offsets rather than decoded characters",
            query: r#"WITH t AS (SELECT unhex('00FF10') AS a) SELECT unhex(array_to_string(list_transform(regexp_extract_all(list_transform([struct_pack(t := array_to_string(list_transform(regexp_extract_all(hex("a"), '..'), lambda b: chr(57344 + CAST('0x' || b AS INTEGER))), ''), n := CAST(2 AS BIGINT))], lambda p: right(p['t'], (CASE WHEN p['n'] < 0 THEN 0 WHEN p['n'] > 2147483647 THEN 2147483647 ELSE p['n'] END)))[1], '.'), lambda c: lpad(hex(unicode(c) - 57344), 2, '0')), '')) AS r FROM t"#,
            expected_sql: "SUBSTRING(`a`, LENGTH(`a`) - CAST(CASE WHEN",
        },
        ConvertTestCase {
            description: "search offsets outside DuckDB's unsigned range must raise before the past-end check",
            query: "SELECT CAST(list_transform([struct_pack(n := '', h := 'é', p := CAST(2 AS BIGINT))], lambda s: CASE WHEN s['p'] IS NOT NULL AND s['h'] IS NOT NULL AND s['n'] IS NOT NULL THEN list_transform([greatest(s['p'], 1)], lambda f: list_transform([strpos(substr(s['h'], f), s['n'])], lambda i: CASE WHEN i = 0 OR f > greatest(length(s['h']), 1) THEN 0 ELSE i + f - 1 END)[1])[1] END)[1] AS DECIMAL(9,0)) AS r",
            expected_sql: "> 4294967295L THEN RAISE_ERROR('Substring offset outside of supported range') WHEN GREATEST(",
        },
        ConvertTestCase {
            description: "a negative start before the first character returns an empty tail",
            query: "SELECT list_transform([struct_pack(t := 'é', s := CAST(-2 AS BIGINT))], lambda p: list_transform([struct_pack(t := p['t'], s := (CASE WHEN p['s'] < -2147483647 THEN -2147483647 WHEN p['s'] > 2147483647 THEN 2147483647 ELSE p['s'] END))], lambda q: CASE WHEN q['s'] < 0 AND -q['s'] > length(q['t']) THEN '' ELSE substring(q['t'], (CASE WHEN q['s'] = 0 THEN 1 ELSE q['s'] END)) END)[1])[1] AS r",
            expected_sql: "> LENGTH('é') THEN '' ELSE SUBSTRING('é', CAST(IF(",
        },
        ConvertTestCase {
            description: "a byte cannot match across the middle of two hex pairs",
            query: r#"WITH t AS (SELECT unhex('0FF0') AS h, unhex('FF') AS n) SELECT CAST(strpos(array_to_string(list_transform(regexp_extract_all(hex("h"), '..'), lambda b: chr(57344 + CAST('0x' || b AS INTEGER))), ''), array_to_string(list_transform(regexp_extract_all(hex("n"), '..'), lambda b: chr(57344 + CAST('0x' || b AS INTEGER))), '')) AS DECIMAL(9,0)) AS r FROM t"#,
            expected_sql: "REGEXP_REPLACE(HEX(`n`), '(..)', DECODE(UNHEX('3A2431'), 'UTF-8'))) + 2L) DIV 3",
        },
        ConvertTestCase {
            description: "zero compares exactly even when the full integer range does not fit",
            query: "WITH t AS (SELECT 0.2::DECIMAL(10,1) AS x) SELECT bool_and((x <> 0)) AS r FROM t",
            expected_sql: "<> CAST(CAST('0' AS INT) AS DECIMAL(10,1))",
        },
        ConvertTestCase {
            description: "positive denominator keeps the guarded PI quotient",
            query: r#"SELECT (CASE WHEN 2=0 THEN CAST(CAST('divide by zero' AS INTEGER) AS "NULL") ELSE pi()/2 END) AS r"#,
            expected_sql: "CAST(PI() AS DOUBLE) / CAST(CAST('2' AS INT) AS DOUBLE)",
        },
        ConvertTestCase {
            description: "replacement precedes uppercase mapping",
            query: r#"WITH t AS (SELECT 'Ab' AS v) SELECT list_transform([replace(v, 'A','a')], lambda s: CASE WHEN contains(upper(s), 'X') THEN CAST(CAST(CAST('bad text' AS INTEGER) AS "NULL") AS VARCHAR) ELSE s END)[1] AS r FROM t"#,
            expected_sql: "CASE `s` WHEN 'ab' THEN 'AB' END",
        },
        ConvertTestCase {
            description: "negative magnitudes are positive before the log",
            query: r#"WITH t AS (SELECT CAST(-2.5 AS DOUBLE) AS f) SELECT list_transform([CAST(list_transform([CAST(abs("f") AS DOUBLE)], lambda z: nullif(z, 0))[1] AS DOUBLE)], lambda x: CASE WHEN x <= 0 THEN CAST(CAST(CAST('bad input' AS INTEGER) AS "NULL") AS DOUBLE) ELSE ln(x) END)[1] AS l FROM t"#,
            expected_sql: "NULLIF(ABS(`f`), 0D)",
        },
    ];
    for test_case in test_cases {
        let converted = analyze_databricks(test_case.query).expect("guarded scalar");
        assert!(
            converted.sql.contains(test_case.expected_sql),
            "{}: {}",
            test_case.description,
            converted.sql
        );
    }
}

#[test]
fn given_guarded_moments_when_converting_then_require_the_same_complete_pairs() {
    let test_cases = [
        PairMomentTestCase {
            description: "the original partition preserves the cross product",
            replace: ("", ""),
            expected_guarded_product: Some(true),
        },
        PairMomentTestCase {
            description: "the count drops a different set of rows",
            replace: ("IS NOT NULL", "IS NULL"),
            expected_guarded_product: None,
        },
        PairMomentTestCase {
            description: "one count has a different partition",
            replace: ("OVER ()", "OVER (PARTITION BY \"x\")"),
            expected_guarded_product: None,
        },
        PairMomentTestCase {
            description: "one coordinate allows an inexact product",
            replace: ("67108864", "67108865"),
            expected_guarded_product: None,
        },
    ];
    let moment = pair_moments(
        ("CAST(\"x\" AS DOUBLE)", None),
        ("\"y\"", None),
        ("REGR_SXY", " OVER ()"),
        "CAST(CAST('inexact pair moments' AS INTEGER) AS \"NULL\")",
    );
    let query = format!(
        "WITH t AS (SELECT 2::DECIMAL(38,0) AS x, 1.25::DOUBLE AS y) SELECT {moment} AS m FROM t"
    );
    for test_case in test_cases {
        let (from, to) = test_case.replace;
        let converted = analyze_databricks(&query.replacen(from, to, 1));
        let guarded = converted.ok().map(|result| {
            result.sql.contains("(CAST(`x` AS DOUBLE)) * (`y`)")
                && result.sql.contains("RAISE_ERROR('inexact pair moments')")
        });
        assert_eq!(
            guarded, test_case.expected_guarded_product,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_positional_rows_when_converting_then_preserve_names_and_decimal_types() {
    let test_cases = [
        ConvertTestCase {
            description: "a named VALUES column retains NULLs and the first row's BIGINT width",
            query: "WITH t(x) AS (VALUES (CAST(1 AS BIGINT)),(NULL),(2)) SELECT COUNT(x) AS n FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS BIGINT) AS `x` UNION ALL SELECT CAST(NULL AS BIGINT) AS `x` UNION ALL SELECT CAST(CAST('2' AS INT) AS BIGINT) AS `x`) SELECT COUNT(`x`) AS `n` FROM `t`",
        },
        ConvertTestCase {
            description: "the ordinal and flag bind in CTE column order",
            query: "WITH t(i,x) AS (VALUES (1::BIGINT,TRUE::BOOLEAN),(2,FALSE)) SELECT x FROM t ORDER BY i",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS BIGINT) AS `i`, CAST(true AS BOOLEAN) AS `x` UNION ALL SELECT CAST(CAST('2' AS INT) AS BIGINT) AS `i`, CAST(false AS BOOLEAN) AS `x`) SELECT `x` AS `x` FROM `t` ORDER BY `i` ASC NULLS LAST",
        },
        ConvertTestCase {
            description: "keep a final short chunk and a constant newline between chunks",
            query: "SELECT array_to_string(regexp_extract_all('abcde', '.{1,2}'), chr(10)) AS r",
            expected_sql: "SELECT IF(ARRAY_SIZE(REGEXP_EXTRACT_ALL('abcde', '(?d).{1,2}', 0)) > 0 AND ARRAY_SIZE(ARRAY_COMPACT(REGEXP_EXTRACT_ALL('abcde', '(?d).{1,2}', 0))) = 0, NULL, ARRAY_JOIN(CAST(REGEXP_EXTRACT_ALL('abcde', '(?d).{1,2}', 0) AS ARRAY<STRING>), DECODE(UNHEX('0A'), 'UTF-8'))) AS `r`",
        },
        ConvertTestCase {
            description: "positional hex values inherit the first binary column name",
            query: "WITH t AS (SELECT unhex('0F') AS b UNION ALL SELECT unhex('FF')) SELECT octet_length(b) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT TO_BINARY(IF('0F' RLIKE '[^0-9a-fA-F]', '??', CONCAT(REPEAT('0', LENGTH('0F') % 2), '0F')), 'HEX') AS `b` UNION ALL SELECT TO_BINARY(IF('FF' RLIKE '[^0-9a-fA-F]', '??', CONCAT(REPEAT('0', LENGTH('FF') % 2), 'FF')), 'HEX') AS `b`) SELECT CAST(OCTET_LENGTH(`b`) AS BIGINT) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a sign fits one decimal digit including the negative branch",
            query: "SELECT sign(-2)::DECIMAL(1,0) AS r",
            expected_sql: "SELECT CAST(CAST(NANVL(SIGN(CAST('-2' AS INT)), 0D) AS TINYINT) AS DECIMAL(1,0)) AS `r`",
        },
        ConvertTestCase {
            description: "replace a trailing run after a literal dot using the absolute end and shifted capture",
            query: r"SELECT regexp_replace('1.200', '(\.[0-9]*?)0+$', '\1') AS r",
            expected_sql: "SELECT REGEXP_REPLACE('1.200', DECODE(UNHEX('5C41283F733A282E2A3F2929283F3A283F6429285C2E5B302D395D2A3F29302B5C7A29'), 'UTF-8'), DECODE(UNHEX('24312432'), 'UTF-8')) AS `r`",
        },
        ConvertTestCase {
            description: "period ends use the last month of a quarter and the Sunday of an ISO week",
            query: "WITH t AS (SELECT CAST('2024-05-15' AS DATE) AS d) SELECT CAST(date_trunc('year',d)+INTERVAL 1 YEAR AS DATE)-1 AS y, CAST(date_trunc('quarter',d)+INTERVAL 1 QUARTER AS DATE)-1 AS q, CAST(date_trunc('week',d)+INTERVAL 1 WEEK AS DATE)-1 AS w FROM t",
            expected_sql: "WITH `t` AS (SELECT DATE '2024-05-15' AS `d`) SELECT MAKE_DATE(YEAR(`d`), 12, 31) AS `y`, LAST_DAY(ADD_MONTHS(TRUNC(`d`, 'QUARTER'), 2)) AS `q`, DATE_ADD(TRUNC(`d`, 'WEEK'), 6) AS `w` FROM `t`",
        },
        ConvertTestCase {
            description: "a finite leap day renders as ISO text",
            query: "SELECT last_day(DATE '2024-02-01')::VARCHAR AS r",
            expected_sql: "SELECT CAST(LAST_DAY(DATE '2024-02-01') AS STRING) AS `r`",
        },
        ConvertTestCase {
            description: "a binary length guard checks bytes and preserves the binary result",
            query: "SELECT list_transform([unhex('41')], lambda b: CASE WHEN octet_length(b) > 4 THEN CAST(CAST(CAST('too long' AS INTEGER) AS \"NULL\") AS BLOB) ELSE b END)[1] AS r",
            expected_sql: "SELECT TRY_ELEMENT_AT(TRANSFORM(ARRAY(TO_BINARY(IF('41' RLIKE '[^0-9a-fA-F]', '??', CONCAT(REPEAT('0', LENGTH('41') % 2), '41')), 'HEX')), b -> CASE WHEN (CAST(OCTET_LENGTH(`b`) AS BIGINT) > CAST('4' AS INT)) THEN CAST(RAISE_ERROR('too long') AS BINARY) ELSE `b` END), CASE WHEN CAST('1' AS INT) BETWEEN -2147483647 AND 2147483647 THEN NULLIF(CAST(CAST('1' AS INT) AS INT), 0) END) AS `r`",
        },
        ConvertTestCase {
            description: "projection positions use output names and explicit null ordering",
            query: "SELECT 9 AS a, 2 AS b ORDER BY 2 DESC, 1",
            expected_sql: "SELECT CAST('9' AS INT) AS `a`, CAST('2' AS INT) AS `b` ORDER BY `b` DESC NULLS LAST, `a` ASC NULLS LAST",
        },
        ConvertTestCase {
            description: "calendar day differences fit seven digits even across leap days",
            query: "SELECT (DATE '2020-03-01' - DATE '2020-02-28')::DECIMAL(7,0) AS r",
            expected_sql: "SELECT CAST((CAST(UNIX_DATE(DATE '2020-03-01') AS BIGINT) - UNIX_DATE(DATE '2020-02-28')) AS DECIMAL(7,0)) AS `r`",
        },
        ConvertTestCase {
            description: "nested Base64 guards bind the outer input and raise only for non-null failures",
            query: "SELECT list_transform(['YQ=='], lambda src: CASE WHEN src IS NOT NULL THEN coalesce(list_transform([src], lambda b: CASE WHEN regexp_full_match(b, '(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?') THEN hex(from_base64(b)) END)[1], CAST(CAST(CAST('invalid base64' AS INTEGER) AS \"NULL\") AS VARCHAR)) END) AS r",
            expected_sql: r"SELECT TRANSFORM(CAST(ARRAY('YQ==') AS ARRAY<STRING>), src -> CASE WHEN src IS NOT NULL THEN COALESCE(TRY_ELEMENT_AT(TRANSFORM(CAST(ARRAY(`src`) AS ARRAY<STRING>), x -> CASE WHEN LENGTH(x) % 4 = 0 AND x RLIKE r'\A[A-Za-z0-9+/]*={0,2}\z' THEN HEX(UNBASE64(x)) END), CASE WHEN CAST('1' AS INT) BETWEEN -2147483647 AND 2147483647 THEN NULLIF(CAST(CAST('1' AS INT) AS INT), 0) END), CAST(RAISE_ERROR('invalid base64') AS STRING)) END) AS `r`",
        },
        ConvertTestCase {
            description: "unguarded hex pads an odd digit and returns null for invalid UTF-8",
            query: "SELECT list_transform(['041','FF'], lambda x: try(decode(unhex(x)))) AS r",
            expected_sql: "SELECT TRANSFORM(CAST(ARRAY('041', 'FF') AS ARRAY<STRING>), x -> TRY_VALIDATE_UTF8(CAST(UNHEX(CONCAT(REPEAT('0', LENGTH(x) % 2), x)) AS STRING))) AS `r`",
        },
        ConvertTestCase {
            description: "zero keeps the restored decimal precision and scale",
            query: "WITH t AS (SELECT 2.50::DECIMAL(10,2) AS a) SELECT coalesce(a,0)::DECIMAL(10,2) AS x, nullif(a,0) AS y FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('2.50' AS DECIMAL(3,2)) AS DECIMAL(10,2)) AS `a`) SELECT COALESCE(`a`, CAST(0 AS DECIMAL(10,2))) AS `x`, NULLIF(`a`, CAST(0 AS DECIMAL(10,2))) AS `y` FROM `t`",
        },
        ConvertTestCase {
            description: "a closed double cast keeps the checked sine instead of permitting a rounding difference",
            query: "WITH t AS (SELECT 1::DOUBLE AS x) SELECT sin(x::DOUBLE) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DOUBLE) AS `x`) SELECT CASE WHEN `x` IS NULL THEN CAST(NULL AS DOUBLE) WHEN CAST(`x` AS DOUBLE) = CAST('1.0' AS DOUBLE) THEN CAST('0.8414709848078965' AS DOUBLE) ELSE RAISE_ERROR('Unexpected DOUBLE input') END AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a December date can belong to the following ISO week year",
            query: "WITH t AS (SELECT DATE '2019-12-30' AS d) SELECT isoyear(d)::DECIMAL(4,0) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT DATE '2019-12-30' AS `d`) SELECT CAST(CAST(EXTRACT(YEAROFWEEK FROM `d`) AS BIGINT) AS DECIMAL(4,0)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "bounded operands leave a carry digit before restoring the full result width",
            query: "SELECT (1::DECIMAL(18,0)::DECIMAL(38,0) + 2::DECIMAL(38,0)) AS r",
            expected_sql: "SELECT CAST((CAST(CAST(CAST(CAST('1' AS INT) AS DECIMAL(18,0)) AS DECIMAL(38,0)) AS DECIMAL(18,0)) + CAST(CAST(CAST('2' AS INT) AS DECIMAL(38,0)) AS DECIMAL(18,0))) AS DECIMAL(38,0)) AS `r`",
        },
        ConvertTestCase {
            description: "the lower digest half keeps big-endian digits above the signed range",
            query: "SELECT CAST(CAST(('0x' || right(md5('abc'), 16)) AS UBIGINT) AS DECIMAL(38,0)) AS r",
            expected_sql: "SELECT CAST(CONV(RIGHT(MD5('abc'), 16), 16, 10) AS DECIMAL(38,0)) AS `r`",
        },
        ConvertTestCase {
            description: "a two-digit hex prefix keeps the first byte of a multibyte character",
            query: "SELECT CAST(CAST('0x' || rpad(hex('é'), 2, '0') AS INTEGER) AS DECIMAL(4,0)) AS r",
            expected_sql: "SELECT CAST(CONV(RPAD(HEX('é'), CAST('2' AS INT), '0'), 16, 10) AS DECIMAL(4,0)) AS `r`",
        },
        ConvertTestCase {
            description: "a local code point can replace the empty string sentinel without changing nulls",
            query: "SELECT list_transform([unicode('')], lambda u: CASE WHEN u = -1 THEN 0 ELSE u END) AS r",
            expected_sql: "SELECT TRANSFORM(ARRAY(IF('' = '', -1, AGGREGATE(TRANSFORM(REGEXP_EXTRACT_ALL(HEX(SUBSTRING('', 1, 1)), '..', 0), octet -> CAST(CONV(octet, 16, 10) AS INT)), 0, (cp, b) -> cp * 64 + (b & CASE WHEN b < 128 THEN 127 WHEN b < 192 THEN 63 WHEN b < 224 THEN 31 WHEN b < 240 THEN 15 ELSE 7 END)))), u -> CASE WHEN (`u` = CAST('-1' AS INT)) THEN CAST('0' AS INT) ELSE `u` END) AS `r`",
        },
        ConvertTestCase {
            description: "a null is a distinct choice alongside a non-null value",
            query: "WITH t AS (SELECT 'a' AS x UNION ALL SELECT CAST(NULL AS VARCHAR)) SELECT CASE WHEN count(DISTINCT struct_pack(v := \"x\")) OVER () > 1 THEN CAST(CAST('ambiguous choice' AS INTEGER) AS \"NULL\") ELSE min(\"x\") OVER () END AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT 'a' AS `x` UNION ALL SELECT CAST(NULL AS STRING) AS `x`) SELECT CASE WHEN SIZE(COLLECT_SET(NAMED_STRUCT('v', `x`)) OVER ()) > 1 THEN RAISE_ERROR('ambiguous choice') ELSE MIN(`x`) OVER () END AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "an odd hex digit raises before the decoder can pad it",
            query: "SELECT list_transform(['0a','b'], lambda v: CASE WHEN v IS NOT NULL THEN coalesce(CASE WHEN regexp_full_match(v, '(?:[0-9A-Fa-f]{2})*') THEN upper(v) END, CAST(CAST(CAST('invalid hex' AS INTEGER) AS \"NULL\") AS VARCHAR)) END) AS r",
            expected_sql: "SELECT TRANSFORM(CAST(ARRAY('0a', 'b') AS ARRAY<STRING>), x -> CASE WHEN x IS NOT NULL THEN COALESCE(CASE WHEN LENGTH(x) % 2 = 0 AND NOT (x RLIKE '[^0-9A-Fa-f]') THEN UPPER(x) END, CAST(RAISE_ERROR('invalid hex') AS STRING)) END) AS `r`",
        },
        ConvertTestCase {
            description: "a tie on all qualified output values is unobservable",
            query: "WITH t AS (SELECT 1 AS n UNION ALL SELECT 1 AS n) SELECT t.n AS x FROM t ORDER BY t.n LIMIT 1",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `n` UNION ALL SELECT CAST('1' AS INT) AS `n`) SELECT `t`.`n` AS `x` FROM `t` ORDER BY `t`.`n` ASC NULLS LAST LIMIT 1",
        },
        ConvertTestCase {
            description: "full partitions preserve signed bits, nullable boolean sums and conditional counts",
            query: "WITH t AS (SELECT 1::DECIMAL(1,0) AS g, 3::DECIMAL(38,0) AS x, TRUE AS b) SELECT CAST(bit_xor(x::HUGEINT) OVER (PARTITION BY g) AS DECIMAL(38,0)) AS m, (sum(b::BOOLEAN) OVER () = 1) AS s, CAST(count(CASE WHEN x IS NOT NULL THEN 1 END) OVER () AS DECIMAL(2,0)) AS n FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `g`, CAST(CAST('3' AS INT) AS DECIMAL(38,0)) AS `x`, true AS `b`) SELECT CAST(BIT_XOR(CAST(`x` AS BIGINT)) OVER (PARTITION BY `g`) AS DECIMAL(38,0)) AS `m`, (SUM(CAST(`b` AS BIGINT)) OVER () = 1L) AS `s`, CAST(COUNT(CASE WHEN (`x` IS NOT NULL) THEN CAST('1' AS INT) END) OVER () AS DECIMAL(2,0)) AS `n` FROM `t`",
        },
        ConvertTestCase {
            description: "date record extraction retains the invalid endpoint guard",
            query: "SELECT (list_transform([struct_pack(l:=DATE '2024-01-01', r:=DATE '2024-01-02')], lambda d: CASE WHEN d['l'] < d['r'] THEN struct_pack(b:=d['l'],e:=d['r']) ELSE CAST(CAST('invalid endpoints' AS INTEGER) AS \"NULL\") END)[1])['e'] AS r",
            expected_sql: "SELECT (GET(TRANSFORM(ARRAY(NAMED_STRUCT('l', DATE '2024-01-01', 'r', DATE '2024-01-02')), p -> CASE WHEN (p.`l` < p.`r`) THEN NAMED_STRUCT('b', p.`l`, 'e', p.`r`) ELSE RAISE_ERROR('invalid endpoints') END), 0)).`e` AS `r`",
        },
        ConvertTestCase {
            description: "only nonempty groups survive both the count guard and subtotal filter",
            query: "WITH t AS (SELECT 1 AS a) SELECT a FROM t WHERE a > 5 GROUP BY ROLLUP(a) HAVING count(*) > 0 AND ((a IS NULL))",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `a`) SELECT `a` AS `a` FROM `t` WHERE (`a` > CAST('5' AS INT)) GROUP BY ROLLUP(`a`) HAVING COUNT(*) > 0 AND `a` IS NULL",
        },
        ConvertTestCase {
            description: "repeated rollup keys retain their bit positions when sorted by mask",
            query: "WITH t AS (SELECT 1 AS a, 2 AS b) SELECT a, b, CAST(grouping_id(b,a,a) AS DECIMAL(2,0)) AS m FROM t GROUP BY ROLLUP(a,b) ORDER BY CAST(grouping_id(b,a,a) AS DECIMAL(2,0)), a, b",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `a`, CAST('2' AS INT) AS `b`) SELECT `a` AS `a`, `b` AS `b`, CAST(GROUPING(`b`) * 4L + GROUPING(`a`) * 2L + GROUPING(`a`) * 1L AS DECIMAL(2,0)) AS `m` FROM `t` GROUP BY ROLLUP(`a`, `b`) ORDER BY `m` ASC NULLS LAST, `a` ASC NULLS LAST, `b` ASC NULLS LAST",
        },
        ConvertTestCase {
            description: "the local row keeps its integer test separate from its text result",
            query: "SELECT list_transform([row('a', 2)], lambda p: CASE WHEN p[2] = 2 THEN p[1] ELSE 'x' END) AS r",
            expected_sql: "SELECT TRANSFORM(ARRAY(NAMED_STRUCT('_field_1', 'a', '_field_2', CAST('2' AS INT))), p -> CASE WHEN (`p`.`_field_2` = CAST('2' AS INT)) THEN `p`.`_field_1` ELSE 'x' END) AS `r`",
        },
        ConvertTestCase {
            description: "an aliased series projection keeps its qualified column and bounded remainders",
            query: "SELECT min(CAST(((\"G\".\"S$Q\" + 128) % 256 - 128) AS DECIMAL(3,0))) AS lo, CAST(count(DISTINCT CAST((\"G\".\"S$Q\" % 128) AS DECIMAL(3,0))) AS DECIMAL(18,0)) AS n FROM (SELECT CAST(range AS BIGINT) AS \"S$Q\" FROM range(300)) AS \"G\"",
            expected_sql: "SELECT MIN(CAST((IF((`G`.`S$Q` + CAST('128' AS INT)) = -9223372036854775808 AND CAST('256' AS INT) = -1, (-(`G`.`S$Q` + CAST('128' AS INT))), ((`G`.`S$Q` + CAST('128' AS INT)) % CAST('256' AS INT))) - CAST('128' AS INT)) AS DECIMAL(3,0))) AS `lo`, CAST(COUNT(DISTINCT CAST(IF(`G`.`S$Q` = -9223372036854775808 AND CAST('128' AS INT) = -1, (-`G`.`S$Q`), (`G`.`S$Q` % CAST('128' AS INT))) AS DECIMAL(3,0))) AS DECIMAL(18,0)) AS `n` FROM (SELECT CAST(`range` AS BIGINT) AS `S$Q` FROM (SELECT 0L + id * (1L) AS `range` FROM RANGE(300))) AS `G`",
        },
        ConvertTestCase {
            description: "a typed raise fails wherever it is evaluated",
            query: "SELECT (CAST(CAST(CAST('sqlbabel:939#e2b4f8bbcd30: Too many arguments' AS INTEGER) AS \"NULL\") AS TIMESTAMPTZ) IS NULL) AS n",
            expected_sql: "SELECT (CAST(RAISE_ERROR('sqlbabel:939#e2b4f8bbcd30: Too many arguments') AS TIMESTAMP) IS NULL) AS `n`",
        },
        ConvertTestCase {
            description: "a packed binding reads its members by case-insensitive key",
            query: "SELECT list_transform([struct_pack(t := 'abc', n := 2)], lambda p: CASE WHEN p['N'] = 2 THEN p['t'] ELSE 'x' END)[1] AS r",
            expected_sql: "SELECT TRY_ELEMENT_AT(TRANSFORM(ARRAY(NAMED_STRUCT('t', 'abc', 'n', CAST('2' AS INT))), p -> CASE WHEN (`p`.`n` = CAST('2' AS INT)) THEN `p`.`t` ELSE 'x' END), CASE WHEN CAST('1' AS INT) BETWEEN -2147483647 AND 2147483647 THEN NULLIF(CAST(CAST('1' AS INT) AS INT), 0) END) AS `r`",
        },
        ConvertTestCase {
            description: "a failed integer cast in the guard raises only on the selected branch",
            query: "SELECT list_transform([2::BIGINT], lambda n: CASE WHEN n > 3 THEN CAST(CAST('too many' AS INTEGER) AS \"NULL\") ELSE 'ok' END) AS r",
            expected_sql: "SELECT TRANSFORM(ARRAY(CAST(CAST('2' AS INT) AS BIGINT)), n -> CASE WHEN (`n` > CAST('3' AS INT)) THEN RAISE_ERROR('too many') ELSE 'ok' END) AS `r`",
        },
        ConvertTestCase {
            description: "a proven width permits column padding without hiding an empty fill error",
            query: "WITH t AS (SELECT 3::DECIMAL(38,0) AS n, 'ab' AS f) SELECT lpad('x', t.n::BIGINT::INT, t.f) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('3' AS INT) AS DECIMAL(38,0)) AS `n`, 'ab' AS `f`) SELECT IF(`t`.`f` = '' AND CAST(CAST(ROUND(`t`.`n`, 0) AS BIGINT) AS INT) > LENGTH('x'), RAISE_ERROR('Insufficient padding'), LPAD('x', CAST(CAST(ROUND(`t`.`n`, 0) AS BIGINT) AS INT), `t`.`f`)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "integer and bigint branches share a signed bigint result",
            query: "SELECT CASE WHEN false THEN 1 ELSE 2::BIGINT END AS r",
            expected_sql: "SELECT CASE WHEN false THEN CAST('1' AS INT) ELSE CAST(CAST('2' AS INT) AS BIGINT) END AS `r`",
        },
        ConvertTestCase {
            description: "small whole counts fit BIGINT even when the declared decimal is wider",
            query: "WITH t AS (SELECT 3::DECIMAL(38,0) AS n UNION ALL SELECT NULL::DECIMAL(38,0)) SELECT t.n::BIGINT AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('3' AS INT) AS DECIMAL(38,0)) AS `n` UNION ALL SELECT CAST(NULL AS DECIMAL(38,0)) AS `n`) SELECT CAST(ROUND(`t`.`n`, 0) AS BIGINT) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a bounded whole column can share the fractional comparison scale",
            query: "WITH t AS (SELECT 1.50::DECIMAL(10,2) AS a, 2::DECIMAL(38,0) AS b) SELECT t.a <> t.b AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('1.50' AS DECIMAL(3,2)) AS DECIMAL(10,2)) AS `a`, CAST(CAST('2' AS INT) AS DECIMAL(38,0)) AS `b`) SELECT (CAST(`t`.`a` AS DECIMAL(38,2)) <> CAST(`t`.`b` AS DECIMAL(38,2))) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a comparison flag preserves true, false and unknown as nullable integers",
            query: "WITH t AS (SELECT TRUE AS b UNION ALL SELECT FALSE UNION ALL SELECT NULL::BOOLEAN) SELECT CAST(t.b AS BIGINT) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT true AS `b` UNION ALL SELECT false AS `b` UNION ALL SELECT CAST(NULL AS BOOLEAN) AS `b`) SELECT CAST(`t`.`b` AS BIGINT) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "the local date keeps the day before the epoch and preserves NULL",
            query: "WITH t AS (SELECT '1969-12-31 23:59:59.999999'::TIMESTAMP AS d UNION ALL SELECT NULL::TIMESTAMP) SELECT CAST(t.d AS DATE) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(TIMESTAMP_MICROS(-1) AS TIMESTAMP_NTZ) AS `d` UNION ALL SELECT CAST(NULL AS TIMESTAMP_NTZ) AS `d`) SELECT CAST(`t`.`d` AS DATE) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a unique one-digit key bounds both the row count and the distinct count",
            query: "WITH t AS (SELECT 1::DECIMAL(1,0) AS i UNION ALL SELECT 2::DECIMAL(1,0)) SELECT CAST(count(*) AS DECIMAL(2,0)) AS n, CAST(count(distinct t.i) AS DECIMAL(2,0)) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `i` UNION ALL SELECT CAST(CAST('2' AS INT) AS DECIMAL(1,0)) AS `i`) SELECT CAST(COUNT(*) AS DECIMAL(2,0)) AS `n`, CAST(COUNT(DISTINCT `i`) AS DECIMAL(2,0)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "the inner transform reads the outer element before binding its own parameter",
            query: "SELECT list_transform(['41'], lambda src: list_transform([src], lambda v: CASE WHEN regexp_full_match(v, '(?:[0-9A-Fa-f]{2})*') THEN upper(v) END)[1]) AS r",
            expected_sql: "SELECT TRANSFORM(CAST(ARRAY('41') AS ARRAY<STRING>), src -> TRY_ELEMENT_AT(TRANSFORM(CAST(ARRAY(`src`) AS ARRAY<STRING>), x -> CASE WHEN LENGTH(x) % 2 = 0 AND NOT (x RLIKE '[^0-9A-Fa-f]') THEN UPPER(x) END), CASE WHEN CAST('1' AS INT) BETWEEN -2147483647 AND 2147483647 THEN NULLIF(CAST(CAST('1' AS INT) AS INT), 0) END)) AS `r`",
        },
        ConvertTestCase {
            description: "stripping the offset keeps the local hour even across midnight UTC",
            query: "WITH t AS (SELECT '2024-01-01 23:24:56.750 -0800' AS s) SELECT CAST(hour(make_timestamp((epoch_ns(CAST(regexp_replace(t.s, ' [+-][0-9:]+$', '') AS TIMESTAMP_NS)) // 1000 - (CASE WHEN epoch_ns(CAST(regexp_replace(t.s, ' [+-][0-9:]+$', '') AS TIMESTAMP_NS)) % 1000 < 0 THEN 1 ELSE 0 END)))) AS DECIMAL(2,0)) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT '2024-01-01 23:24:56.750 -0800' AS `s`) SELECT CAST(CAST(HOUR(CAST(TIMESTAMP_MICROS((UNIX_MICROS(CAST(CAST(REGEXP_REPLACE(`s`, ' [+-][0-9:]+$', '') AS TIMESTAMP_NTZ) AS TIMESTAMP)) * 1000L) DIV 1000L) AS TIMESTAMP_NTZ)) AS BIGINT) AS DECIMAL(2,0)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a nanosecond before midnight still has hour 23",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(1,0)) AS i) FROM (SELECT 1 AS i, '23:59:59.999999999'::TIME_NS AS a)) SELECT CAST(hour(t.a) AS DECIMAL(2,0)) AS r FROM t ORDER BY t.i",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `i`, 86399000000L AS `a`) SELECT CAST(CAST(`t`.`a` DIV 3600000000L AS BIGINT) AS DECIMAL(2,0)) AS `r` FROM `t` ORDER BY `t`.`i` ASC NULLS LAST",
        },
        ConvertTestCase {
            description: "a digest can accompany a weekday from an exact timestamp",
            query: "WITH t AS (SELECT 'abc' AS s, '2024-01-01'::TIMESTAMP_NS AS d) SELECT sha256(t.s) AS h, strftime(t.d, '%a') AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT 'abc' AS `s`, CAST(TIMESTAMP_MICROS(1704067200000000) AS TIMESTAMP_NTZ) AS `d`) SELECT SHA2(`t`.`s`, 256) AS `h`, DATE_FORMAT(`t`.`d`, 'EEE') AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "the last nanosecond before midnight formats as the preceding second",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(1,0)) AS i) FROM (SELECT 1 AS i, '1969-12-31 23:59:59.999999999'::TIMESTAMP_NS AS a)) SELECT strftime(t.a, '%Y-%m-%d %H:%M:%S') AS r FROM t ORDER BY t.i",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `i`, CAST(TIMESTAMP_MICROS(-1) AS TIMESTAMP_NTZ) AS `a`) SELECT DATE_FORMAT(`t`.`a`, 'yyyy-MM-dd HH:mm:ss') AS `r` FROM `t` ORDER BY `t`.`i` ASC NULLS LAST",
        },
        ConvertTestCase {
            description: "distinct nanoseconds in the same negative microsecond keep their order",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(1,0)) AS i) FROM (SELECT 1 AS i, '1969-12-31 23:59:59.999999998'::TIMESTAMP_NS AS a, '1969-12-31 23:59:59.999999999'::TIMESTAMP_NS AS b)) SELECT t.a < t.b AS r FROM t ORDER BY t.i",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `i`, CAST(CAST('-2' AS INT) AS BIGINT) AS `a`, CAST(CAST('-1' AS INT) AS BIGINT) AS `b`) SELECT (`t`.`a` < `t`.`b`) AS `r` FROM `t` ORDER BY `t`.`i` ASC NULLS LAST",
        },
        ConvertTestCase {
            description: "the explicit floor keeps the nanosecond before midnight in the preceding day",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(1,0)) AS i) FROM (SELECT 1 AS i, '1969-12-31 23:59:59.999999999'::TIMESTAMP_NS AS a)) SELECT CAST(make_timestamp((epoch_ns(t.a) // 1000 - (CASE WHEN epoch_ns(t.a) % 1000 < 0 THEN 1 ELSE 0 END))) AS DATE) AS r FROM t ORDER BY t.i",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `i`, CAST(TIMESTAMP_MICROS(-1) AS TIMESTAMP_NTZ) AS `a`) SELECT CAST(CAST(TIMESTAMP_MICROS((UNIX_MICROS(CAST(`a` AS TIMESTAMP)) * 1000L) DIV 1000L) AS TIMESTAMP_NTZ) AS DATE) AS `r` FROM `t` ORDER BY `t`.`i` ASC NULLS LAST",
        },
        ConvertTestCase {
            description: "the quotient and remainder can use the same finite timestamp literal",
            query: "SELECT CAST(make_timestamp((epoch_ns('1970-01-01'::TIMESTAMP_NS) // 1000 - (CASE WHEN epoch_ns('1970-01-01'::TIMESTAMP_NS) % 1000 < 0 THEN 1 ELSE 0 END))) AS DATE) AS r",
            expected_sql: "SELECT CAST(CAST(TIMESTAMP_MICROS((UNIX_MICROS(CAST(CAST(TIMESTAMP_MICROS(0) AS TIMESTAMP_NTZ) AS TIMESTAMP)) * 1000L) DIV 1000L) AS TIMESTAMP_NTZ) AS DATE) AS `r`",
        },
        ConvertTestCase {
            description: "the last microsecond before 1970 stays in the preceding year",
            query: "WITH t AS (SELECT '1969-12-31 23:59:59.999999'::TIMESTAMP_NS AS d) SELECT CAST(year(make_timestamp((epoch_ns(t.d) // 1000 - (CASE WHEN epoch_ns(t.d) % 1000 < 0 THEN 1 ELSE 0 END)))) AS DECIMAL(4,0)) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(TIMESTAMP_MICROS(-1) AS TIMESTAMP_NTZ) AS `d`) SELECT CAST(CAST(YEAR(CAST(TIMESTAMP_MICROS((UNIX_MICROS(CAST(`d` AS TIMESTAMP)) * 1000L) DIV 1000L) AS TIMESTAMP_NTZ)) AS BIGINT) AS DECIMAL(4,0)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "direct double casts preserve extra fractional and significant digits",
            query: "SELECT CAST(0.30000000000000004 AS DOUBLE) AS x, CAST(123456789.12345678 AS DOUBLE) AS y, CAST(0.0000000001 AS DOUBLE) AS z",
            expected_sql: "SELECT CAST('0.30000000000000004' AS DOUBLE) AS `x`, CAST('123456789.12345678' AS DOUBLE) AS `y`, CAST('0.0000000001' AS DOUBLE) AS `z`",
        },
        ConvertTestCase {
            description: "the sign takes no decimal digit and the scale counts against the double bound",
            query: "WITH t AS (SELECT 1.25::DECIMAL(38,10) AS d) SELECT t.d::DOUBLE AS r, CAST(-12 AS DECIMAL(2,0)) AS n FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('1.25' AS DECIMAL(3,2)) AS DECIMAL(38,10)) AS `d`) SELECT CAST(`t`.`d` AS DOUBLE) AS `r`, CAST(CAST('-12' AS INT) AS DECIMAL(2,0)) AS `n` FROM `t`",
        },
        ConvertTestCase {
            description: "an ordered minimum and a boolean reduction keep their scalar types",
            query: "WITH t AS (SELECT 'b' AS s, TRUE AS b, 1.25::DECIMAL(3,2) AS d) SELECT min(t.d) OVER (ORDER BY t.s NULLS LAST) AS m, bool_and(CAST(t.b AS BOOLEAN)) OVER () AS a FROM t",
            expected_sql: "WITH `t` AS (SELECT 'b' AS `s`, true AS `b`, CAST(CAST('1.25' AS DECIMAL(3,2)) AS DECIMAL(3,2)) AS `d`) SELECT MIN(`d`) OVER (ORDER BY `s` ASC NULLS LAST) AS `m`, BOOL_AND(`b`) OVER () AS `a` FROM `t`",
        },
        ConvertTestCase {
            description: "a square uses the same double element on both sides",
            query: "SELECT list_transform([1.5::DOUBLE, NULL], lambda v: v * v) AS r",
            expected_sql: "SELECT TRANSFORM(CAST(ARRAY(CAST(CAST('1.5' AS DECIMAL(2,1)) AS DOUBLE), NULL) AS ARRAY<DOUBLE>), x -> x * x) AS `r`",
        },
        ConvertTestCase {
            description: "reject incomplete padding before decoding Base64",
            query: "SELECT list_transform(['YQ==','YQ',''],lambda v: CASE WHEN regexp_full_match(v, '(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?') THEN hex(from_base64(v)) END) AS r",
            expected_sql: r"SELECT TRANSFORM(CAST(ARRAY('YQ==', 'YQ', '') AS ARRAY<STRING>), x -> CASE WHEN LENGTH(x) % 4 = 0 AND x RLIKE r'\A[A-Za-z0-9+/]*={0,2}\z' THEN HEX(UNBASE64(x)) END) AS `r`",
        },
        ConvertTestCase {
            description: "only whole bytes pass the hex guard and invalid UTF-8 yields null",
            query: "SELECT list_transform(['41','ff','3',''],lambda v: CASE WHEN regexp_full_match(v, '(?:[0-9A-Fa-f]{2})*') THEN try(decode(unhex(v))) END) AS r",
            expected_sql: "SELECT TRANSFORM(CAST(ARRAY('41', 'ff', '3', '') AS ARRAY<STRING>), x -> CASE WHEN LENGTH(x) % 2 = 0 AND NOT (x RLIKE '[^0-9A-Fa-f]') THEN TRY_VALIDATE_UTF8(CAST(UNHEX(x) AS STRING)) END) AS `r`",
        },
        ConvertTestCase {
            description: "hex normalization preserves empty strings and rejects odd lengths",
            query: "SELECT list_transform(['41','ff','3',''],lambda v: CASE WHEN regexp_full_match(v, '(?:[0-9A-Fa-f]{2})*') THEN upper(v) END) AS r",
            expected_sql: "SELECT TRANSFORM(CAST(ARRAY('41', 'ff', '3', '') AS ARRAY<STRING>), x -> CASE WHEN LENGTH(x) % 2 = 0 AND NOT (x RLIKE '[^0-9A-Fa-f]') THEN UPPER(x) END) AS `r`",
        },
        ConvertTestCase {
            description: "distinct ordering resolves the projected alias after deduplication",
            query: "WITH t AS (SELECT 'b' AS g UNION ALL SELECT 'a') SELECT DISTINCT t.g AS label FROM t ORDER BY t.g ASC NULLS LAST LIMIT 1",
            expected_sql: "WITH `t` AS (SELECT 'b' AS `g` UNION ALL SELECT 'a' AS `g`) SELECT DISTINCT `t`.`g` AS `label` FROM `t` ORDER BY `label` ASC NULLS LAST LIMIT 1",
        },
        ConvertTestCase {
            description: "the epoch comparison preserves millisecond truncation at midnight",
            query: "WITH t AS (SELECT CAST('2024-01-01' AS DATE) AS d) SELECT epoch_ns(CAST(\"d\" AS TIMESTAMP_NS)) < epoch_us(date_trunc('ms', now()))::HUGEINT*1000 AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT DATE '2024-01-01' AS `d`) SELECT (CAST(`d` AS TIMESTAMP_NTZ) < CAST(DATE_TRUNC('MILLISECOND', CURRENT_TIMESTAMP()) AS TIMESTAMP_NTZ)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "midnight and the UTC statement clock both fit microseconds",
            query: "WITH t AS (SELECT CAST('2024-01-01' AS DATE) AS d) SELECT CAST(\"d\" AS TIMESTAMP_NS) < CAST(timezone('UTC', get_current_timestamp()) AS TIMESTAMP_NS) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT DATE '2024-01-01' AS `d`) SELECT (CAST(`d` AS TIMESTAMP_NTZ) < CAST(CURRENT_TIMESTAMP() AS TIMESTAMP_NTZ)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a count consumes an exact clock without returning its reduced precision",
            query: "WITH t AS (SELECT 1::DECIMAL(1,0) AS i, '1970-01-01'::TIMESTAMP_NS AS d UNION ALL SELECT 2::DECIMAL(1,0), NULL::TIMESTAMP_NS) SELECT CAST(count(t.d) OVER () AS DECIMAL(2,0)) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `i`, CAST(TIMESTAMP_MICROS(0) AS TIMESTAMP_NTZ) AS `d` UNION ALL SELECT CAST(CAST('2' AS INT) AS DECIMAL(1,0)) AS `i`, CAST(NULL AS TIMESTAMP_NTZ) AS `d`) SELECT CAST(COUNT(`d`) OVER () AS DECIMAL(2,0)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a time formatted through a nanosecond epoch retains all six fractional digits",
            query: "WITH t AS (SELECT CAST('12:34:56.123456' AS TIME_NS) AS v) SELECT strftime(make_timestamp_ns(epoch_ns(t.v)), '%H:%M:%S.%f') AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT 45296123456L AS `v`) SELECT DATE_FORMAT(TIMESTAMP_MICROS(`t`.`v`), 'HH:mm:ss.SSSSSS') AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "nanosecond formatting pads an exact microsecond time",
            query: "WITH t AS (SELECT CAST('12:34:56.123456' AS TIME_NS) AS v) SELECT strftime(make_timestamp_ns(epoch_ns(t.v)), '%H:%M:%S.%n') AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT 45296123456L AS `v`) SELECT DATE_FORMAT(TIMESTAMP_MICROS(`t`.`v`), 'HH:mm:ss.SSSSSSSSS') AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "preserve local time and normalize a negative zero offset",
            query: r#"WITH t AS (SELECT '2024-02-29 13:14:15.123 -00:00' AS x) SELECT strftime(CAST(regexp_replace("t"."x", ' [+-][0-9:]+$', '') AS TIMESTAMP_NS), '%Y-%m-%d %H:%M:%S.%n') || ' ' || list_transform([replace(split_part("t"."x", ' ', 3), ':', '')], lambda tz: CASE WHEN tz IN ('+0000','-0000') THEN 'Z' ELSE left(tz, 3) || ':' || right(tz, 2) END)[1] AS r FROM t"#,
            expected_sql: "WITH `t` AS (SELECT '2024-02-29 13:14:15.123 -00:00' AS `x`) SELECT concat(left(`t`.`x`, 19), '.', CASE WHEN substring(`t`.`x`, 20, 1) = '.' THEN rpad(trim(substring(`t`.`x`, 21, greatest(length(`t`.`x`), 26) - 26)), 9, '0') ELSE '000000000' END, ' ', CASE WHEN right(replace(right(`t`.`x`, 6), ':', ''), 5) IN ('+0000', '-0000') THEN 'Z' ELSE concat(left(right(replace(right(`t`.`x`, 6), ':', ''), 5), 3), ':', right(right(replace(right(`t`.`x`, 6), ':', ''), 5), 2)) END) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a binary literal does not change a time null test",
            query: "WITH t AS (SELECT CAST('12:34:56.123456' AS TIME_NS) AS v, unhex('ABCD') AS b) SELECT (CASE WHEN t.v IS NOT NULL THEN true END) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT 45296123456L AS `v`, TO_BINARY(IF('ABCD' RLIKE '[^0-9a-fA-F]', '??', CONCAT(REPEAT('0', LENGTH('ABCD') % 2), 'ABCD')), 'HEX') AS `b`) SELECT CASE WHEN (`t`.`v` IS NOT NULL) THEN true END AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a formatted null does not compare the two timestamp precisions",
            query: "WITH t AS (SELECT '1970-01-01'::TIMESTAMP_NS AS v, '1970-01-01'::TIMESTAMPTZ AS z) SELECT strftime(timezone('UTC', CAST(NULL AS TIMESTAMPTZ)), '%S.%n') || ' Z' AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(TIMESTAMP_MICROS(0) AS TIMESTAMP_NTZ) AS `v`, TIMESTAMP_MICROS(0) AS `z`) SELECT (DATE_FORMAT(CAST(CAST(NULL AS TIMESTAMP) AS TIMESTAMP_NTZ), 'ss.SSSSSSSSS') || ' Z') AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "count skips nulls and the unique decimal key bounds its result",
            query: "WITH t AS (SELECT CAST(1 AS DECIMAL(1,0)) AS i, 'a' AS s UNION ALL SELECT CAST(2 AS DECIMAL(1,0)), NULL::VARCHAR) SELECT CAST(count(t.s) OVER (ORDER BY t.i NULLS LAST ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS DECIMAL(2,0)) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `i`, 'a' AS `s` UNION ALL SELECT CAST(CAST('2' AS INT) AS DECIMAL(1,0)) AS `i`, CAST(NULL AS STRING) AS `s`) SELECT CAST(COUNT(`s`) OVER (ORDER BY `i` ASC NULLS LAST ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS DECIMAL(2,0)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "an explicit decimal holds all 38 digits without a floating point intermediate",
            query: "SELECT CAST(-99999999999999999999999999999999999999 AS DECIMAL(38,0)) AS a, CAST(0.1234567891 AS DECIMAL(38,10)) AS b",
            expected_sql: "SELECT CAST('-99999999999999999999999999999999999999' AS DECIMAL(38,0)) AS `a`, CAST('0.1234567891' AS DECIMAL(38,10)) AS `b`",
        },
        ConvertTestCase {
            description: "the UTC session supplies the missing offset without overriding explicit offsets",
            query: "SELECT CAST('1969-12-31 23:59:59.999999' AS TIMESTAMPTZ) AS a, CAST('1970-01-01 01:00:00+01:00' AS TIMESTAMPTZ) AS b",
            expected_sql: "SELECT TIMESTAMP_MICROS(-1) AS `a`, TIMESTAMP_MICROS(0) AS `b`",
        },
        ConvertTestCase {
            description: "a closed column of small decimal integers converts exactly to double",
            query: "WITH t AS (SELECT CAST(12 AS DECIMAL(38,0)) AS i) SELECT CAST(t.i AS DOUBLE) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('12' AS INT) AS DECIMAL(38,0)) AS `i`) SELECT CAST(`t`.`i` AS DOUBLE) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a unique decimal ordinal orders lag with a row-dependent default",
            query: "WITH t AS (SELECT CAST(2 AS DECIMAL(2,0)) AS i, 'a' AS s, 'x' AS d UNION ALL SELECT CAST(1 AS DECIMAL(2,0)), 'b', 'y') SELECT lag(t.s, 1, CAST(t.d AS VARCHAR)) OVER (ORDER BY t.i NULLS LAST) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('2' AS INT) AS DECIMAL(2,0)) AS `i`, 'a' AS `s`, 'x' AS `d` UNION ALL SELECT CAST(CAST('1' AS INT) AS DECIMAL(2,0)) AS `i`, 'b' AS `s`, 'y' AS `d`) SELECT LAG(`t`.`s`, 1, CAST(`t`.`d` AS STRING)) OVER (ORDER BY `i` ASC NULLS LAST) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "qualified grouping keys bind to the visible alias",
            query: "WITH t AS (SELECT 'a' AS g, 1 AS i UNION ALL SELECT 'a', 2) SELECT p.g AS g, max(p.i) AS r FROM t AS p GROUP BY p.g",
            expected_sql: "WITH `t` AS (SELECT 'a' AS `g`, CAST('1' AS INT) AS `i` UNION ALL SELECT 'a' AS `g`, CAST('2' AS INT) AS `i`) SELECT `p`.`g` AS `g`, MAX(`p`.`i`) AS `r` FROM `t` AS `p` GROUP BY `g`",
        },
        ConvertTestCase {
            description: "an exact timestamp comparison retains the last microsecond before the epoch",
            query: "WITH t AS (SELECT CAST('1969-12-31 23:59:59.999999' AS TIMESTAMP_NS) AS d) SELECT t.d < CAST('1970-01-01' AS TIMESTAMP_NS) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(TIMESTAMP_MICROS(-1) AS TIMESTAMP_NTZ) AS `d`) SELECT (`t`.`d` < CAST(TIMESTAMP_MICROS(0) AS TIMESTAMP_NTZ)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "positional union rows inherit the first row's names",
            query: "WITH t AS (SELECT 1 AS i, 'x' AS s UNION ALL SELECT 2, 'y' UNION ALL SELECT 3, 'z') SELECT t.s AS r FROM t ORDER BY t.i NULLS LAST",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `i`, 'x' AS `s` UNION ALL SELECT CAST('2' AS INT) AS `i`, 'y' AS `s` UNION ALL SELECT CAST('3' AS INT) AS `i`, 'z' AS `s`) SELECT `t`.`s` AS `r` FROM `t` ORDER BY `t`.`i` ASC NULLS LAST",
        },
        ConvertTestCase {
            description: "a decimal replacement applies to the named column in every branch",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(2,0)) AS i) FROM (SELECT 'x' AS s, 7 AS i UNION ALL SELECT 'y', 12)) SELECT i FROM t",
            expected_sql: "WITH `t` AS (SELECT 'x' AS `s`, CAST(CAST('7' AS INT) AS DECIMAL(2,0)) AS `i` UNION ALL SELECT 'y' AS `s`, CAST(CAST('12' AS INT) AS DECIMAL(2,0)) AS `i`) SELECT `i` AS `i` FROM `t`",
        },
    ];
    for test_case in test_cases {
        let converted = analyze_databricks(test_case.query).expect("query converts");
        assert_eq!(
            converted.sql, test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_incompatible_rows_when_converting_then_refuse_the_union() {
    let test_cases = [
        RefuseTestCase {
            description: "a later fraction widens the VALUES type",
            query: "WITH t(x) AS (VALUES (1::BIGINT),(2.5)) SELECT x FROM t",
            expected_reason: "matching literal",
        },
        RefuseTestCase {
            description: "a later integer can exceed the first row's BIGINT range",
            query: "WITH t(x) AS (VALUES (1::BIGINT),(9223372036854775808)) SELECT x FROM t",
            expected_reason: "matching literal",
        },
        RefuseTestCase {
            description: "a short list of names cannot drop a value",
            query: "WITH t(x) AS (VALUES (1::BIGINT,2::BIGINT)) SELECT x FROM t",
            expected_reason: "one typed value column",
        },
        RefuseTestCase {
            description: "column names collide even when the case differs",
            query: "WITH t(i,I) AS (VALUES (1::BIGINT,1::BIGINT)) SELECT * FROM t",
            expected_reason: "distinct names",
        },
        RefuseTestCase {
            description: "Databricks would add a zero before the decimal point",
            query: "SELECT CAST(.10 AS VARCHAR) AS x",
            expected_reason: "no Databricks cast",
        },
        RefuseTestCase {
            description: "a narrowed position sum must reserve a carry digit",
            query: "SELECT CAST((CAST(9 AS DECIMAL(38,0)) + CAST(1 AS DECIMAL(38,0))) AS DECIMAL(1,0)) AS r",
            expected_reason: "no Databricks cast",
        },
        RefuseTestCase {
            description: "a leading zero makes the repetition literal in DuckDB",
            query: "SELECT regexp_extract_all('abcde', '.{1,02}') AS r",
            expected_reason: "shared nonempty literal pattern",
        },
        RefuseTestCase {
            description: "a week ending after the four-digit calendar is outside the transport range",
            query: "WITH t AS (SELECT CAST('9999-12-31' AS DATE) AS d) SELECT CAST(date_trunc('week',d)+INTERVAL 1 WEEK AS DATE)-1 AS w FROM t",
            expected_reason: "no exact Databricks arithmetic",
        },
        RefuseTestCase {
            description: "order positions are one based",
            query: "SELECT 2 AS a ORDER BY 0",
            expected_reason: "expected a finite projected column position",
        },
        RefuseTestCase {
            description: "a later wide value prevents narrowing a whole addend",
            query: "WITH t AS (SELECT 1::DECIMAL(38,0) AS a UNION ALL SELECT 1000000000000000000::DECIMAL(38,0)) SELECT (coalesce(a,0)::DECIMAL(38,0)::DECIMAL(38,0)+1::DECIMAL(38,0)) AS r FROM t",
            expected_reason: "no exact Databricks arithmetic",
        },
        RefuseTestCase {
            description: "seventeen digest digits can overflow the intermediate unsigned cast",
            query: "SELECT CAST(CAST(('0x' || left(md5('abc'), 17)) AS UBIGINT) AS DECIMAL(38,0)) AS r",
            expected_reason: "no Databricks cast from Varchar to Unsigned",
        },
        RefuseTestCase {
            description: "a numeric prefix cannot justify ignoring the rest of a string",
            query: "SELECT CAST(CAST(('0x' || right('1g', 16)) AS UBIGINT) AS DECIMAL(38,0)) AS r",
            expected_reason: "no Databricks cast from Varchar to Unsigned",
        },
        RefuseTestCase {
            description: "an alias matching the sort key does not order the underlying value",
            query: "WITH t AS (SELECT 1 AS n, 2 AS v UNION ALL SELECT 1, 3) SELECT t.v AS n FROM t ORDER BY t.n LIMIT 1",
            expected_reason: "deterministic row selection",
        },
        RefuseTestCase {
            description: "a later row can require more than 64 bits in a partition",
            query: "WITH t AS (SELECT 1::DECIMAL(38,0) AS x UNION ALL SELECT 9223372036854775808::DECIMAL(38,0)) SELECT CAST(bit_or(x::HUGEINT) OVER () AS DECIMAL(38,0)) AS m FROM t",
            expected_reason: "no Databricks window rule for BIT_OR",
        },
        RefuseTestCase {
            description: "an ordered bit window must not drop the ordering",
            query: "WITH t AS (SELECT 1::DECIMAL(38,0) AS x) SELECT CAST(bit_or(x::HUGEINT) OVER (ORDER BY x) AS DECIMAL(38,0)) AS m FROM t",
            expected_reason: "`order_by` set on over",
        },
        RefuseTestCase {
            description: "a pair of integers is not a date record",
            query: "SELECT list_transform([struct_pack(l:=1,r:=2)], lambda d: d['l'] < d['r'])[1] AS r",
            expected_reason: "expected a singleton transform over date pairs",
        },
        RefuseTestCase {
            description: "a filter can remove every row before cube expansion",
            query: "WITH t AS (SELECT 1 AS a, 2 AS b) SELECT a,b,CAST(grouping_id(a,b) AS DECIMAL(1,0)) AS m FROM t WHERE a > 5 GROUP BY CUBE(a,b)",
            expected_reason: "grand totals require a nonempty input",
        },
        RefuseTestCase {
            description: "a disjunction can keep the grand total even when no rows reach the rollup",
            query: "WITH t AS (SELECT 1 AS a) SELECT a FROM t WHERE a > 5 GROUP BY ROLLUP(a) HAVING count(*) > 0 OR (a IS NULL)",
            expected_reason: "grand totals require a nonempty input",
        },
        RefuseTestCase {
            description: "an empty generator cannot seed a rollup total",
            query: "SELECT a FROM range(0) AS t(a) GROUP BY ROLLUP(a)",
            expected_reason: "grand totals require a nonempty input",
        },
        RefuseTestCase {
            description: "the empty grouping set requires a total after filtering",
            query: "WITH t AS (SELECT 1 AS a) SELECT a FROM t WHERE a > 5 GROUP BY GROUPING SETS ((t.a), ())",
            expected_reason: "grand totals require a nonempty input",
        },
        RefuseTestCase {
            description: "a four-bit grouping mask can exceed one decimal digit",
            query: "WITH t AS (SELECT 1 AS a) SELECT CAST(grouping_id(a,a,a,a) AS DECIMAL(1,0)) AS m FROM t GROUP BY CUBE(a)",
            expected_reason: "decimal wide enough for the mask",
        },
        RefuseTestCase {
            description: "a column outside the cube has no grouping bit",
            query: "WITH t AS (SELECT 1 AS a, 2 AS b) SELECT CAST(grouping_id(b) AS DECIMAL(1,0)) AS m FROM t GROUP BY CUBE(a)",
            expected_reason: "expected grouping columns",
        },
        RefuseTestCase {
            description: "a remainder wider than the decimal digits cannot narrow",
            query: "SELECT CAST((\"G\".\"S\" % 1001) AS DECIMAL(3,0)) AS v FROM (SELECT CAST(range AS BIGINT) AS \"S\" FROM range(5)) AS \"G\"",
            expected_reason: "no Databricks cast from Signed { bits: 64 } to Decimal { precision: 3, scale: 0 }",
        },
        RefuseTestCase {
            description: "a local row cannot supply a field beyond its arity",
            query: "SELECT list_transform([row('a', 2)], lambda p: CASE WHEN p[3] = 2 THEN p[1] ELSE 'x' END) AS r",
            expected_reason: "no input column named p",
        },
        RefuseTestCase {
            description: "an hour projection cannot justify losing precision in a sibling result",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(1,0)) AS i) FROM (SELECT 1 AS i, '23:59:59.999999999'::TIME_NS AS a)) SELECT CAST(hour(t.a) AS DECIMAL(2,0)) AS r, t.a AS s FROM t ORDER BY t.i",
            expected_reason: "no Databricks conversion for this DuckDB custom cast",
        },
        RefuseTestCase {
            description: "a nanosecond format must not lose the final digits",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(1,0)) AS i) FROM (SELECT 1 AS i, '1969-12-31 23:59:59.999999999'::TIMESTAMP_NS AS a)) SELECT strftime(t.a, '%S.%n') AS r FROM t ORDER BY t.i",
            expected_reason: "no Databricks conversion for this DuckDB custom cast",
        },
        RefuseTestCase {
            description: "one width outside INT prevents narrowing even if every count fits BIGINT",
            query: "WITH t AS (SELECT 3::DECIMAL(38,0) AS n UNION ALL SELECT 2147483648::DECIMAL(38,0)) SELECT t.n::BIGINT::INT AS r FROM t",
            expected_reason: "no Databricks cast from Signed",
        },
        RefuseTestCase {
            description: "a single out-of-range count prevents narrowing the column",
            query: "WITH t AS (SELECT 3::DECIMAL(38,0) AS n UNION ALL SELECT 9223372036854775808::DECIMAL(38,0)) SELECT t.n::BIGINT AS r FROM t",
            expected_reason: "no Databricks cast from Decimal",
        },
        RefuseTestCase {
            description: "a zoned instant needs a time zone before choosing a date",
            query: "WITH t AS (SELECT '1970-01-01 00:00:00+00'::TIMESTAMPTZ AS d) SELECT CAST(t.d AS DATE) AS r FROM t",
            expected_reason: "no Databricks cast from TimestampTz to Date",
        },
        RefuseTestCase {
            description: "a different correction cannot be folded away",
            query: "WITH t AS (SELECT '1969-12-31 23:59:59.999999'::TIMESTAMP_NS AS d) SELECT CAST(year(make_timestamp((epoch_ns(t.d) // 1000 - (CASE WHEN epoch_ns(t.d) % 1000 < 0 THEN 1 ELSE 1 END)))) AS DECIMAL(4,0)) AS r FROM t",
            expected_reason: "column node",
        },
        RefuseTestCase {
            description: "a year requires four digits",
            query: "WITH t AS (SELECT '1969-12-31'::TIMESTAMP_NS AS d) SELECT CAST(year(t.d) AS DECIMAL(3,0)) AS r FROM t",
            expected_reason: "to Decimal",
        },
        RefuseTestCase {
            description: "double casts of decimals wider than the 64-bit representation remain unproven",
            query: "SELECT CAST(0.123456789012345678 AS DOUBLE) AS r",
            expected_reason: "no exact Databricks conversion for numeric literal",
        },
        RefuseTestCase {
            description: "the scale counts against the double bound for a qualified column",
            query: "WITH t AS (SELECT 1000000.00::DECIMAL(38,10) AS d) SELECT t.d::DOUBLE AS r FROM t",
            expected_reason: "to Double",
        },
        RefuseTestCase {
            description: "signed zeros may tie with distinct bits in a maximum",
            query: "WITH t AS (SELECT '0.0'::DOUBLE AS x UNION ALL SELECT '-0.0'::DOUBLE) SELECT max(t.x) OVER () AS r FROM t",
            expected_reason: "aggregate window",
        },
        RefuseTestCase {
            description: "a boolean reduction cannot discard a type-changing cast",
            query: "WITH t AS (SELECT 1 AS i) SELECT bool_or(CAST(t.i AS BOOLEAN)) OVER () AS r FROM t",
            expected_reason: "aggregate window",
        },
        RefuseTestCase {
            description: "a hex check on a lambda variable cannot validate an outer value",
            query: "WITH t AS (SELECT 'xz' AS other) SELECT list_transform(['41'],lambda v: CASE WHEN regexp_full_match(v, '(?:[0-9A-Fa-f]{2})*') THEN upper(other) END) AS r FROM t",
            expected_reason: "over its parameters",
        },
        RefuseTestCase {
            description: "a whole-second literal still declares nine digits",
            query: "SELECT CAST('2024-01-01 10:00:00' AS TIMESTAMP_NS) AS r",
            expected_reason: "nanosecond_truncation",
        },
        RefuseTestCase {
            description: "trailing zeros do not authorize changing the declared type",
            query: "SELECT TIMESTAMP_NS '2024-01-01 10:00:00.123456000' AS r",
            expected_reason: "nanosecond_truncation",
        },
        RefuseTestCase {
            description: "a midnight outside the nanosecond range must not become a valid timestamp",
            query: "WITH t AS (SELECT CAST('2300-01-01' AS DATE) AS d) SELECT CAST(\"d\" AS TIMESTAMP_NS) < CAST(timezone('UTC', get_current_timestamp()) AS TIMESTAMP_NS) AS r FROM t",
            expected_reason: "custom cast",
        },
        RefuseTestCase {
            description: "a count must not change the clock type in another output",
            query: "WITH t AS (SELECT 1::DECIMAL(1,0) AS i, '1970-01-01'::TIMESTAMP_NS AS d) SELECT t.d AS d, CAST(count(t.d) OVER () AS DECIMAL(2,0)) AS r FROM t",
            expected_reason: "declared precision",
        },
        RefuseTestCase {
            description: "a repeated key gives no bound for a narrow count",
            query: "WITH t AS (SELECT CAST(1 AS DECIMAL(1,0)) AS i UNION ALL SELECT CAST(1 AS DECIMAL(1,0))) SELECT CAST(count(*) OVER () AS DECIMAL(2,0)) AS r FROM t",
            expected_reason: "decimal range",
        },
        RefuseTestCase {
            description: "a wide integer cannot overflow the declared decimal",
            query: "SELECT CAST(99999999999999999999999999999999999999 AS DECIMAL(37,0)) AS r",
            expected_reason: "numeric literal",
        },
        RefuseTestCase {
            description: "one large whole value leaves too few digits for the comparison scale",
            query: "WITH t AS (SELECT 1::DECIMAL(38,0) AS b UNION ALL SELECT 1000000000000000000000000000000000000::DECIMAL(38,0)) SELECT t.b >= 1.25::DECIMAL(10,2) AS r FROM t",
            expected_reason: "no shared comparison type",
        },
        RefuseTestCase {
            description: "even one large decimal invalidates an exact double cast",
            query: "WITH t AS (SELECT CAST(12 AS DECIMAL(38,0)) AS i UNION ALL SELECT CAST(9007199254740993 AS DECIMAL(38,0))) SELECT CAST(t.i AS DOUBLE) AS r FROM t",
            expected_reason: "to Double",
        },
        RefuseTestCase {
            description: "a repeated decimal key leaves lag ambiguous",
            query: "WITH t AS (SELECT CAST(1 AS DECIMAL(2,0)) AS i, 'a' AS s UNION ALL SELECT CAST(1 AS DECIMAL(2,0)), 'b') SELECT lag(t.s) OVER (ORDER BY t.i) AS r FROM t",
            expected_reason: "ties",
        },
        RefuseTestCase {
            description: "a nullable decimal key does not prove a total order",
            query: "WITH t AS (SELECT CAST(NULL AS DECIMAL(2,0)) AS i, 'a' AS s UNION ALL SELECT CAST(NULL AS DECIMAL(2,0)), 'b') SELECT lead(t.s) OVER (ORDER BY t.i) AS r FROM t",
            expected_reason: "ties",
        },
        RefuseTestCase {
            description: "a table alias hides the original name",
            query: "WITH t AS (SELECT 1 AS i) SELECT max(t.i) AS r FROM t AS p",
            expected_reason: "no input named t",
        },
        RefuseTestCase {
            description: "a filter can still distinguish instants in the same microsecond",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(1,0)) AS i) FROM (SELECT 1 AS i, '1969-12-31 23:59:59.999999998'::TIMESTAMP_NS AS a, '1969-12-31 23:59:59.999999999'::TIMESTAMP_NS AS b)) SELECT CAST(make_timestamp((epoch_ns(t.a) // 1000 - (CASE WHEN epoch_ns(t.a) % 1000 < 0 THEN 1 ELSE 0 END))) AS DATE) AS r FROM t WHERE t.a = t.b ORDER BY t.i",
            expected_reason: "custom cast",
        },
        RefuseTestCase {
            description: "the positive infinity sentinel is not a finite timestamp literal",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(1,0)) AS i) FROM (SELECT 1 AS i, '2262-04-11 23:47:16.854775807'::TIMESTAMP_NS AS a)) SELECT t.a IS NULL AS r FROM t ORDER BY t.i",
            expected_reason: "custom cast",
        },
        RefuseTestCase {
            description: "one nanosecond must not round to zero in a comparison",
            query: "WITH t AS (SELECT CAST('1970-01-01 00:00:00.000000001' AS TIMESTAMP_NS) AS d) SELECT t.d = CAST('1970-01-01' AS TIMESTAMP_NS) AS r FROM t",
            expected_reason: "custom cast",
        },
        RefuseTestCase {
            description: "a signed one-digit key can have more than nine distinct values",
            query: "WITH t AS (SELECT 1::DECIMAL(1,0) AS i UNION ALL SELECT 2::DECIMAL(1,0)) SELECT CAST(count(distinct t.i) AS DECIMAL(1,0)) AS r FROM t",
            expected_reason: "aggregate_function",
        },
        RefuseTestCase {
            description: "a repeated key cannot bound the row count",
            query: "WITH t AS (SELECT 1::DECIMAL(1,0) AS i UNION ALL SELECT 1::DECIMAL(1,0)) SELECT CAST(count(*) AS DECIMAL(2,0)) AS r FROM t",
            expected_reason: "star",
        },
        RefuseTestCase {
            description: "promoting an ordinary timestamp to nanoseconds can overflow",
            query: "WITH t AS (SELECT '1970-01-01'::TIMESTAMP_NS AS d) SELECT d < '2400-01-01'::TIMESTAMP AS r FROM t",
            expected_reason: "custom cast",
        },
        RefuseTestCase {
            description: "a typed timestamp literal can also overflow during promotion",
            query: "WITH t AS (SELECT '1970-01-01'::TIMESTAMP_NS AS d) SELECT TIMESTAMP '1500-01-01' < d AS r FROM t",
            expected_reason: "custom cast",
        },
        RefuseTestCase {
            description: "a timestamp outside the signed nanosecond range must still fail",
            query: "WITH t AS (SELECT CAST('2400-01-01' AS TIMESTAMP_NS) AS d) SELECT t.d IS NULL AS r FROM t",
            expected_reason: "custom cast",
        },
        RefuseTestCase {
            description: "a later row cannot change the type of a positional column",
            query: "WITH t AS (SELECT 1 AS i UNION ALL SELECT '2') SELECT i FROM t",
            expected_reason: "equal column types",
        },
        RefuseTestCase {
            description: "an ordinal that overflows the replacement cannot be rounded or omitted",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(1,0)) AS i) FROM (SELECT 1 AS i UNION ALL SELECT 10)) SELECT i FROM t",
            expected_reason: "decimal",
        },
        RefuseTestCase {
            description: "the cast cannot move below a fractional union",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(2,0)) AS i) FROM (SELECT 1 AS i UNION ALL SELECT 1.5)) SELECT i FROM t",
            expected_reason: "integer literals",
        },
        RefuseTestCase {
            description: "normalising a replacement must not drop a filter",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(2,0)) AS i) FROM (SELECT 1 AS i UNION ALL SELECT 2) WHERE i > 1) SELECT i FROM t",
            expected_reason: "where_clause",
        },
    ];
    for test_case in test_cases {
        let refused = analyze_databricks(test_case.query).expect_err("query refuses");
        assert!(
            refused.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refused.reason
        );
    }
}
