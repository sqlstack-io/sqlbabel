//! DuckDB projections that require an explicit Databricks result opt-in.

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::tests::test_types::{ReliedTestCase, SignedResultTestCase};

#[test]
fn given_integer_text_when_projecting_a_signed_result_then_refuse_outside_either_range() {
    let largest = 99_999_999_999_999_999_999_999_999_999_999_999_999_i128;
    let test_cases = [
        SignedResultTestCase {
            description: "UINT8",
            expected_min: 0,
            expected_max: 255,
        },
        SignedResultTestCase {
            description: "UINT128",
            expected_min: 0,
            expected_max: largest,
        },
        SignedResultTestCase {
            description: "UTINYINT",
            expected_min: 0,
            expected_max: 255,
        },
        SignedResultTestCase {
            description: "USMALLINT",
            expected_min: 0,
            expected_max: 65535,
        },
        SignedResultTestCase {
            description: "UINTEGER",
            expected_min: 0,
            expected_max: 4294967295,
        },
        SignedResultTestCase {
            description: "UBIGINT",
            expected_min: 0,
            expected_max: 18446744073709551615,
        },
        SignedResultTestCase {
            description: "UHUGEINT",
            expected_min: 0,
            expected_max: largest,
        },
        SignedResultTestCase {
            description: "BIGNUM",
            expected_min: -largest,
            expected_max: largest,
        },
    ];
    for test_case in test_cases {
        let query = |n: i128| {
            format!(
                "WITH t AS (SELECT '{n}' AS x) SELECT CAST(x AS {}) AS r FROM t",
                test_case.description
            )
        };
        for n in [test_case.expected_min, test_case.expected_max] {
            let result = analyze_databricks(&query(n)).expect(test_case.description);
            assert!(
                result
                    .provenance
                    .divergences
                    .contains_key("signed_integer_result"),
                "{}: {n}",
                test_case.description
            );
            assert!(
                result.sql.contains("CAST(`x` AS DECIMAL(38,0))"),
                "{}: {n}",
                test_case.description
            );
        }
        for n in [test_case.expected_min - 1, test_case.expected_max + 1] {
            let refusal = analyze_databricks(&query(n)).expect_err(test_case.description);
            assert!(
                refusal.reason.contains(&format!(
                    "signed_integer_result requires decimal integers in {}..={}",
                    test_case.expected_min, test_case.expected_max
                )),
                "{}: {n}",
                test_case.description
            );
        }
    }
}

#[test]
fn given_direct_results_when_projected_then_require_the_named_opt_in() {
    let test_cases = [
        ReliedTestCase {
            description: "a negative nanosecond count rounds down before the epoch only with permission",
            query: "WITH t AS (SELECT CAST(-1000000001 AS BIGINT) AS n) SELECT make_timestamp_ns(n) AS r FROM t",
            expected_sql: "FLOOR(CAST(IF(ABS(`n`) = 9223372036854775807L, ABS(`n`) + 1L, `n`) AS DECIMAL(20,0)) / 1000)",
            expected_divergences: &["nanosecond_truncation"],
        },
        ReliedTestCase {
            description: "whole seconds in a nanosecond clock still change declared precision",
            query: "SELECT CAST('12:34:56' AS TIME_NS) AS r",
            expected_sql: "CAST(TIMESTAMP_MICROS(45296000000L) AS TIME(6))",
            expected_divergences: &["nanosecond_truncation"],
        },
        ReliedTestCase {
            description: "drop fractional digits toward the past before the epoch",
            query: "SELECT TIMESTAMP_NS '1969-12-31 23:59:59.999999999' AS r",
            expected_sql: "CAST(TIMESTAMP_MICROS(-1L) AS TIMESTAMP_NTZ)",
            expected_divergences: &["nanosecond_truncation"],
        },
        ReliedTestCase {
            description: "round negative millisecond ties away from zero",
            query: "SELECT TIMESTAMP_MS '1969-12-31 23:59:59.999500' AS r",
            expected_sql: "CAST(TIMESTAMP_MICROS(-1000L) AS TIMESTAMP_NTZ)",
            expected_divergences: &["clock_precision"],
        },
        ReliedTestCase {
            description: "a mixed interval keeps all three fields",
            query: "SELECT INTERVAL '1 month -30 days 01:00:00' AS span",
            expected_sql: "ARRAY(1L, -30L, 3600000000L)",
            expected_divergences: &["interval_fields"],
        },
        ReliedTestCase {
            description: "a signed fractional second stays independent of the calendar day",
            query: "WITH t AS (SELECT '1 day -0.000001 seconds'::INTERVAL AS a, INTERVAL '1 day' AS b) SELECT a+b AS r FROM t",
            expected_sql: "ARRAY(0L, 1L, -1L)",
            expected_divergences: &["interval_fields"],
        },
        ReliedTestCase {
            description: "elapsed hours never carry into the calendar field",
            query: "WITH t AS (SELECT '22 hours'::INTERVAL AS a, '-2 hours'::INTERVAL AS b) SELECT a - b AS r FROM t",
            expected_sql: "`a`[2] - `b`[2]",
            expected_divergences: &["interval_fields"],
        },
        ReliedTestCase {
            description: "twenty-four hours stay in the clock field",
            query: "WITH t AS (SELECT 24 AS x) SELECT to_hours(x) AS r FROM t",
            expected_sql: "ARRAY(0L, 0L, `x` * 3600000000L)",
            expected_divergences: &["interval_fields"],
        },
        ReliedTestCase {
            description: "age borrows days from the earlier month",
            query: "WITH t AS (SELECT TIMESTAMP '2024-02-29' AS a, TIMESTAMP '2024-03-01' AS b) SELECT age(a,b) AS r FROM t",
            expected_sql: "DAY(LAST_DAY(LEAST(`a`, `b`)))",
            expected_divergences: &["interval_fields"],
        },
        ReliedTestCase {
            description: "full unsigned digest uses decimal digits in little-endian byte order",
            query: "WITH t AS (SELECT 'abc' AS x) SELECT md5_number(x) AS r FROM t",
            expected_sql: "AGGREGATE(REVERSE(REGEXP_EXTRACT_ALL(MD5(`x`)",
            expected_divergences: &["digest_digits"],
        },
        ReliedTestCase {
            description: "sub-day subtraction keeps the signed microsecond remainder",
            query: "WITH t AS (SELECT '-0.000001 seconds'::INTERVAL AS a, '3 hours'::INTERVAL AS b) SELECT a - b AS r FROM t",
            expected_sql: "MAKE_DT_INTERVAL(0, 0, 0, CAST(`a`[2] - `b`[2] AS DECIMAL(11,0)) / 1000000)",
            expected_divergences: &["interval_result"],
        },
        ReliedTestCase {
            description: "a null interval difference needs no calendar normalization",
            query: "WITH t AS (SELECT '1 day'::INTERVAL AS a, NULL::INTERVAL AS b) SELECT a - b AS r FROM t",
            expected_sql: "CAST(NULL AS INTERVAL DAY TO SECOND)",
            expected_divergences: &["interval_result"],
        },
        ReliedTestCase {
            description: "timestamp subtraction returns a signed day-time interval",
            query: "WITH t AS (SELECT CAST('2000-01-01 00:00:00' AS TIMESTAMP) AS a, CAST('2000-01-02 04:00:00' AS TIMESTAMP) AS b) SELECT a - b AS r FROM t",
            expected_sql: "(`a` - `b`)",
            expected_divergences: &["interval_result"],
        },
        ReliedTestCase {
            description: "a parenthesized day column shares the calendar range checks",
            query: "WITH t AS (SELECT 3 AS x) SELECT INTERVAL (x) DAY AS r FROM t",
            expected_sql: "MAKE_DT_INTERVAL(CAST(`x` * 1L AS INT))",
            expected_divergences: &["interval_result"],
        },
        ReliedTestCase {
            description: "non-finite durations narrow to integer microseconds before the decimal cast",
            query: "WITH t AS (SELECT '-inf'::DOUBLE AS x) SELECT to_milliseconds(x) AS r FROM t",
            expected_sql: "MAKE_DT_INTERVAL(0, 0, 0, CAST(CAST(`x` * 1000L AS BIGINT) AS DECIMAL(11,0)) / 1000000)",
            expected_divergences: &["interval_result"],
        },
        ReliedTestCase {
            description: "months retain their calendar unit",
            query: "WITH t AS (SELECT -3 AS x) SELECT to_quarters(x) AS r FROM t",
            expected_sql: "MAKE_YM_INTERVAL(0, CAST(`x` * 3L AS INT))",
            expected_divergences: &["interval_result"],
        },
        ReliedTestCase {
            description: "calendar overflow narrows the argument before scaling",
            query: "WITH t AS (SELECT 2147483648::BIGINT AS x) SELECT to_weeks(x) AS r FROM t",
            expected_sql: "MAKE_DT_INTERVAL(CAST(CAST(`x` AS INT) * 7L AS INT))",
            expected_divergences: &["interval_result"],
        },
        ReliedTestCase {
            description: "a duration shorter than one day preserves the clock field",
            query: "WITH t AS (SELECT 23 AS x) SELECT to_hours(x) AS r FROM t",
            expected_sql: "MAKE_DT_INTERVAL(0, 0, 0, CAST(`x` * 3600000000L AS DECIMAL(11,0)) / 1000000)",
            expected_divergences: &["interval_result"],
        },
        ReliedTestCase {
            description: "an overflowing number is still one array member",
            query: r#"WITH t AS (SELECT CAST('{"a":[1e400,2]}' AS JSON) AS x) SELECT json_array_length(x,'$.a') AS r FROM t"#,
            expected_sql: "THEN 2",
            expected_divergences: &["signed_integer_result"],
        },
        ReliedTestCase {
            description: "histogram bins retain empty intervals between occupied ones",
            query: "WITH t AS (SELECT 0::BIGINT AS x UNION ALL SELECT 20::BIGINT AS x) SELECT * FROM histogram_values(t,x) ORDER BY ALL",
            expected_sql: "WHERE `x` > 2L AND `x` <= 4L",
            expected_divergences: &["signed_integer_result"],
        },
        ReliedTestCase {
            description: "grouped pair counts may be ordered by the original key",
            query: "WITH t AS (SELECT 'A' AS g, 1 AS x, NULL::INT AS y UNION ALL SELECT 'B' AS g, 2 AS x, 7 AS y) SELECT g, regr_count(y,x) AS r FROM t GROUP BY g ORDER BY g",
            expected_sql: "COUNT(`y`, `x`) AS `r`",
            expected_divergences: &["signed_integer_result"],
        },
        ReliedTestCase {
            description: "negative offsets sort after UTC at the same wall time",
            query: "SELECT timetz_byte_comparable(TIMETZ '00:00:00-03:30') AS r",
            expected_sql: "CAST('1177743785984070199' AS BIGINT)",
            expected_divergences: &["signed_integer_result"],
        },
        ReliedTestCase {
            description: "a signed regression count skips rows missing either member",
            query: "WITH t AS (SELECT 1 AS x, NULL::INT AS y UNION ALL SELECT 2 AS x, 7 AS y) SELECT regr_count(y,x) AS r FROM t",
            expected_sql: "COUNT(`y`, `x`)",
            expected_divergences: &["signed_integer_result"],
        },
        ReliedTestCase {
            description: "the frequency sketch returns only non-null items and no counts",
            query: "WITH t AS (SELECT 1 AS x) SELECT approx_top_k(x,2) AS r FROM t",
            expected_sql: "IF(COUNT(`x`) = 0, NULL, TRANSFORM(APPROX_TOP_K(`x`, 2) FILTER (WHERE `x` IS NOT NULL), entry -> entry.item))",
            expected_divergences: &["approximate_result"],
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks(test_case.query).expect(test_case.description);
        assert!(
            result.sql.contains(test_case.expected_sql),
            "{}",
            test_case.description
        );
        assert_eq!(
            result
                .provenance
                .divergences
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            test_case.expected_divergences,
            "{}",
            test_case.description
        );
    }
}
