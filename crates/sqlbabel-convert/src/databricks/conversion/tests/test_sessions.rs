//! The gap text SESSION_WINDOW casts to an interval, read as Databricks reads it.

use crate::databricks::conversion::_helpers::functions::sessions::gap_interval;
use crate::databricks::conversion::tests::test_types::GapTestCase;

#[test]
fn given_session_gap_text_when_read_then_it_gives_the_interval_databricks_reads_or_none() {
    let test_cases = [
        GapTestCase {
            description: "a plural unit",
            text: "10 minutes",
            expected_interval: Some((0, 0, 600_000_000)),
        },
        GapTestCase {
            description: "a singular unit",
            text: "5 minute",
            expected_interval: Some((0, 0, 300_000_000)),
        },
        GapTestCase {
            description: "an INTERVAL prefix in any case",
            text: "INTERVAL 5 MINUTES",
            expected_interval: Some((0, 0, 300_000_000)),
        },
        GapTestCase {
            description: "a fraction of seconds",
            text: "1.5 seconds",
            expected_interval: Some((0, 0, 1_500_000)),
        },
        GapTestCase {
            description: "a fraction of one microsecond",
            text: "0.000001 seconds",
            expected_interval: Some((0, 0, 1)),
        },
        GapTestCase {
            description: "two units, summed",
            text: "2 HOURS 1.5 SECONDS",
            expected_interval: Some((0, 0, 7_201_500_000)),
        },
        GapTestCase {
            description: "surrounding spaces and a tab between number and unit",
            text: "  3\tminutes  ",
            expected_interval: Some((0, 0, 180_000_000)),
        },
        GapTestCase {
            description: "a plus sign",
            text: "+3 hours",
            expected_interval: Some((0, 0, 10_800_000_000)),
        },
        GapTestCase {
            description: "a negative unit beside a positive one, each kept apart",
            text: "1 day -2 hours",
            expected_interval: Some((0, 1, -7_200_000_000)),
        },
        GapTestCase {
            description: "a unit repeated, which adds",
            text: "1 day 1 day",
            expected_interval: Some((0, 2, 0)),
        },
        GapTestCase {
            description: "weeks as days",
            text: "1 week",
            expected_interval: Some((0, 7, 0)),
        },
        GapTestCase {
            description: "Kelvin sign folds to k",
            text: "1 weeK",
            expected_interval: Some((0, 7, 0)),
        },
        GapTestCase {
            description: "dotted I retains its combining dot",
            text: "1 MİNUTES",
            expected_interval: None,
        },
        GapTestCase {
            description: "years as months",
            text: "1 year",
            expected_interval: Some((12, 0, 0)),
        },
        GapTestCase {
            description: "milliseconds and microseconds",
            text: "100 milliseconds 250 microseconds",
            expected_interval: Some((0, 0, 100_250)),
        },
        GapTestCase {
            description: "a space after the sign, still negative",
            text: "- 5 minutes",
            expected_interval: Some((0, 0, -300_000_000)),
        },
        GapTestCase {
            description: "zero",
            text: "0 seconds",
            expected_interval: Some((0, 0, 0)),
        },
        GapTestCase {
            description: "an abbreviated unit",
            text: "10 mins",
            expected_interval: None,
        },
        GapTestCase {
            description: "a fraction of a unit other than seconds",
            text: "1.5 minutes",
            expected_interval: None,
        },
        GapTestCase {
            description: "a number without a unit",
            text: "10",
            expected_interval: None,
        },
        GapTestCase {
            description: "a unit without a number",
            text: "minutes",
            expected_interval: None,
        },
        GapTestCase {
            description: "no space before the unit",
            text: "5minutes",
            expected_interval: None,
        },
        GapTestCase {
            description: "a comma between units",
            text: "1 hour, 2 minutes",
            expected_interval: None,
        },
        GapTestCase {
            description: "the prefix alone",
            text: "interval",
            expected_interval: None,
        },
        GapTestCase {
            description: "a trailing word",
            text: "10 minutes ago",
            expected_interval: None,
        },
        GapTestCase {
            description: "text outside ASCII",
            text: "5 minutés",
            expected_interval: None,
        },
        GapTestCase {
            description: "seconds whose microseconds just fit a long",
            text: "9223372036854 seconds",
            expected_interval: Some((0, 0, 9_223_372_036_854_000_000)),
        },
        GapTestCase {
            description: "seconds whose microseconds overflow a long",
            text: "9223372036855 seconds",
            expected_interval: None,
        },
        GapTestCase {
            description: "a number above a long",
            text: "9223372036854775808 seconds",
            expected_interval: None,
        },
        GapTestCase {
            description: "days at the int limit",
            text: "2147483647 days",
            expected_interval: Some((0, 2_147_483_647, 0)),
        },
        GapTestCase {
            description: "days past the int limit",
            text: "2147483648 days",
            expected_interval: None,
        },
        GapTestCase {
            description: "years whose months just fit an int",
            text: "178956970 years",
            expected_interval: Some((2_147_483_640, 0, 0)),
        },
        GapTestCase {
            description: "years whose months overflow an int",
            text: "178956971 years",
            expected_interval: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            gap_interval(test_case.text),
            test_case.expected_interval,
            "{}",
            test_case.description
        );
    }
}
