use crate::helpers::{convert_outcome, converted_run_error, run_convert};
use crate::test_types::{ConvertTestCase, RunErrorTestCase};

#[test]
fn given_a_tuple_in_calling_a_volatile_function_when_converting_then_it_is_refused() {
    let test_cases = [ConvertTestCase {
        description: "a tuple IN whose values call a volatile function refuses: each item would call it again",
        sql: "SELECT (LOOKBACK(), 1) IN ((1, 1), (2, 1)) AS hit",
        flags: &["--project", "tests/cli/fixtures/volatile_lookback"],
        mention: "IN of a tuple calling a volatile function",
        expected_outcome: convert_outcome(1, false),
    }];
    for test_case in test_cases {
        assert_eq!(
            run_convert(test_case.sql, test_case.flags, test_case.mention),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_tuple_in_against_a_subquery_when_converting_then_it_is_refused() {
    let test_cases = [
        ConvertTestCase {
            description: "NOT IN a subquery with a NULL second column, which Snowflake answers with no rows",
            sql: "SELECT x FROM (SELECT 1 AS x, 2 AS y) AS t WHERE (x, y) NOT IN (SELECT 3, NULL)",
            flags: &[],
            mention: "IN of a tuple against a subquery",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "NOT IN a subquery with a NULL first column",
            sql: "SELECT x FROM (SELECT 1 AS x, 2 AS y) AS t WHERE (x, y) NOT IN (SELECT NULL, 4)",
            flags: &[],
            mention: "IN of a tuple against a subquery",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "IN a subquery with a NULL first column",
            sql: "SELECT x FROM (SELECT 1 AS x, 2 AS y) AS t WHERE (x, y) IN (SELECT NULL, 2)",
            flags: &[],
            mention: "IN of a tuple against a subquery",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "IN a subquery with a NULL second column",
            sql: "SELECT x FROM (SELECT 1 AS x, 2 AS y) AS t WHERE (x, y) IN (SELECT 1, NULL)",
            flags: &[],
            mention: "IN of a tuple against a subquery",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "IN a subquery returning no rows",
            sql: "SELECT x FROM (SELECT 1 AS x, 2 AS y) AS t WHERE (x, y) IN (SELECT 1, 2 WHERE FALSE)",
            flags: &[],
            mention: "IN of a tuple against a subquery",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "NOT IN a subquery returning no rows",
            sql: "SELECT x FROM (SELECT 1 AS x, 2 AS y) AS t WHERE (x, y) NOT IN (SELECT 1, 2 WHERE FALSE)",
            flags: &[],
            mention: "IN of a tuple against a subquery",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "IN a subquery of columns that are never NULL",
            sql: "SELECT x FROM (SELECT 1 AS x, 2 AS y) AS t WHERE (x, y) IN (SELECT 1, 2)",
            flags: &[],
            mention: "IN of a tuple against a subquery",
            expected_outcome: convert_outcome(1, false),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            run_convert(test_case.sql, test_case.flags, test_case.mention),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_nanoseconds_read_as_a_timestamp_ltz_when_running_then_they_raise() {
    let test_cases = [RunErrorTestCase {
        description: "TO_TIMESTAMP_LTZ of a TIMESTAMP_NTZ(9) beside another TIMESTAMP_LTZ raises \
                      rather than dropping the nanoseconds DuckDB's TIMESTAMPTZ cannot hold",
        sql: "SELECT IFF(TRUE, TO_TIMESTAMP_LTZ('2024-01-02 00:00:00.123456789'::TIMESTAMP_NTZ), \
              '2024-01-03 00:00:00'::TIMESTAMP_LTZ) AS t",
        expected_mention: "timestamp_tz_submicro",
    }];
    for test_case in test_cases {
        assert!(
            converted_run_error(test_case.sql)
                .is_some_and(|error| error.contains(test_case.expected_mention)),
            "{}",
            test_case.description
        );
    }
}
