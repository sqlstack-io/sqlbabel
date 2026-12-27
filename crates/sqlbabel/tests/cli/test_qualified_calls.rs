//! Calls written with their schema, and maybe database, such as `analytics.dev.lookback()`.

use crate::helpers::{convert_outcome, run_convert};
use crate::test_types::ConvertTestCase;

#[test]
fn given_a_qualified_call_when_converting_then_it_is_checked_like_the_function_it_names() {
    let test_cases = [
        ConvertTestCase {
            description: "a subquery calling a qualified volatile function refuses where a lambda wraps it",
            sql: "SELECT DATEADD(day, -3, (SELECT MAX(occurred_at) FROM events \
                  WHERE event_id > analytics.dev.lookback())) AS d",
            flags: &["--project", "tests/cli/fixtures/volatile_lookback"],
            mention: "a subquery calling a function whose result can change between calls",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a qualified call to an undeclared function says where functions are declared",
            sql: "SELECT analytics.dev.missing() AS m",
            flags: &["--project", "tests/cli/fixtures/volatile_lookback"],
            mention: "help: declare the function in the project's `functions/` folder",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a qualified table function call reads the table function it names",
            sql: "SELECT event_id FROM TABLE(analytics.dev.events_after(CAST(1 AS NUMBER(38,0))))",
            flags: &["--project", "tests/cli/fixtures/volatile_lookback"],
            mention: "converting",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "a qualified call to an undeclared table function says where functions are declared",
            sql: "SELECT * FROM TABLE(analytics.dev.missing_rows(1))",
            flags: &["--project", "tests/cli/fixtures/volatile_lookback"],
            mention: "help: declare the function in the project's `functions/` folder",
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
