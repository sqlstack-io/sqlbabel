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
