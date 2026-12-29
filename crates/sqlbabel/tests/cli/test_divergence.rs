use crate::helpers::{convert_outcome, python_report, run_convert, verify_overflow_case};
use crate::test_types::{
    ConvertTestCase, DivergenceOutcome, DivergenceTestCase, FailureKindTestCase,
};

const MARKED: &str = "expected_divergence = \"numeric_range\"\n";

#[test]
fn given_a_recursive_timestamp_when_widening_then_only_proven_steps_can_use_the_range_policy() {
    let shift = "WITH RECURSIVE ticks(stamp,done) AS (SELECT '2024-01-02 00:00:00'::TIMESTAMP_NTZ(6),FALSE \
                 UNION ALL SELECT DATEADD(hour,2,stamp),TRUE FROM ticks WHERE NOT done) SELECT stamp FROM ticks";
    let swap = "WITH RECURSIVE ticks(stamp,later,done) AS (\
                SELECT '2024-01-02 00:00:00'::TIMESTAMP_NTZ(6),'2025-01-01 00:00:00'::TIMESTAMP_NTZ(9),FALSE \
                UNION ALL SELECT later,later,TRUE FROM ticks WHERE NOT done) SELECT stamp FROM ticks";
    let test_cases = [
        FailureKindTestCase {
            description: "DATEADD widens the starting timestamp under the range policy",
            sql: shift,
            flags: &["--allow-differences"],
            expected_converted: true,
            expected_failures: &[("timestamp_range", "loud")],
        },
        FailureKindTestCase {
            description: "strict mode refuses the narrower timestamp range",
            sql: shift,
            flags: &["--strict"],
            expected_converted: false,
            expected_failures: &[],
        },
        FailureKindTestCase {
            description: "a different column has no widening operation to justify the cast",
            sql: swap,
            flags: &["--allow-differences"],
            expected_converted: false,
            expected_failures: &[],
        },
        FailureKindTestCase {
            description: "strict mode also refuses the column swap",
            sql: swap,
            flags: &["--strict"],
            expected_converted: false,
            expected_failures: &[],
        },
    ];
    for test_case in test_cases {
        let report = python_report(test_case.sql, test_case.flags);
        let uses: Vec<_> = report["known_differences"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|usage| {
                usage["construct"] == "node:with"
                    && usage["column"]
                        == test_case.sql.find("stamp").expect("named anchor column") + 1
            })
            .map(|usage| {
                let name = usage["name"].as_str().expect("named difference");
                (
                    name,
                    report["divergence_failures"][name]
                        .as_str()
                        .expect("failure kind"),
                )
            })
            .collect();
        assert_eq!(
            (report["converted"].as_bool(), uses.as_slice()),
            (
                Some(test_case.expected_converted),
                test_case.expected_failures
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_recorded_overflow_when_verifying_then_only_a_declared_expected_divergence_is_accepted() {
    let test_cases = [
        DivergenceTestCase {
            description: "a case marking the divergence the conversion relies on diverges as expected",
            case_marker: MARKED,
            policy_default: "warn",
            expected_outcome: DivergenceOutcome {
                exit_code: Some(0),
                verdict: "diverged".to_owned(),
            },
        },
        DivergenceTestCase {
            description: "the same recording without the marker fails: DuckDB raised, Snowflake did not",
            case_marker: "",
            policy_default: "warn",
            expected_outcome: DivergenceOutcome {
                exit_code: Some(1),
                verdict: "failed".to_owned(),
            },
        },
        DivergenceTestCase {
            description: "a policy refusing the divergence by default makes the conversion refuse",
            case_marker: MARKED,
            policy_default: "refuse",
            expected_outcome: DivergenceOutcome {
                exit_code: Some(0),
                verdict: "refused".to_owned(),
            },
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            verify_overflow_case(test_case.case_marker, test_case.policy_default),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_convert_timezone_of_a_region_name_when_converting_then_it_relies_on_zone_rules_which_strict_refuses()
 {
    let test_cases = [
        ConvertTestCase {
            description: "CONVERT_TIMEZONE to a region name relies on DuckDB's zone rules",
            sql: "SELECT CONVERT_TIMEZONE('UTC', 'Asia/Tokyo', '2024-07-01 12:00:00'::TIMESTAMP_NTZ) AS t",
            flags: &[],
            mention: "(2 known differences allowed: timestamp_range, zone_rules —",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "strict mode refuses CONVERT_TIMEZONE to a region name, whose rules DuckDB reads from its own tz release",
            sql: "SELECT CONVERT_TIMEZONE('UTC', 'Asia/Tokyo', '2024-07-01 12:00:00'::TIMESTAMP_NTZ) AS t",
            flags: &["--strict"],
            mention: "error[SBL0008]: CONVERT_TIMEZONE and TIMESTAMP_TZ_FROM_PARTS use DuckDB's time zone rules",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "CONVERT_TIMEZONE between zones always at offset zero relies on no zone rules",
            sql: "SELECT CONVERT_TIMEZONE('UTC', 'Etc/GMT', '2024-07-01 12:00:00'::TIMESTAMP_NTZ) AS t",
            flags: &[],
            mention: "(1 known difference allowed: timestamp_range —",
            expected_outcome: convert_outcome(0, true),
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
fn given_a_route_when_verbose_then_each_step_keeps_its_difference_summary() {
    let verbose_route = &[
        "--target",
        "bigquery",
        "--no-config",
        "--allow-differences",
        "--verbose",
    ];
    let test_cases = [
        ConvertTestCase {
            description: "a placed ISO week retains BigQuery's timestamp precision limit",
            sql: "SELECT WEEK('2024-01-02 10:00:00'::TIMESTAMP_NTZ) AS w",
            flags: &["--target", "bigquery", "--strict", "--no-config"],
            mention: "temporal_range_raise",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a placed date constructor retains BigQuery's year bounds",
            sql: "SELECT DATE_FROM_PARTS(9999, 13, 1) AS d",
            flags: &["--target", "bigquery", "--strict", "--no-config"],
            mention: "temporal_range_raise",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "the reader warning retains its source label",
            sql: "SELECT CBRT(8.0) AS v",
            flags: verbose_route,
            mention: "Snowflake returned 3.0000000000000004 for CBRT(27)",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "the writer warning retains its note",
            sql: "SELECT CBRT(8.0) AS v",
            flags: verbose_route,
            mention: "BigQuery can round CBRT and LOG2 differently from DuckDB",
            expected_outcome: convert_outcome(0, true),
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
