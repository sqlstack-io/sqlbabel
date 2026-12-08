//! A clock case's date and time columns between each engine's readings, rounded outwards to their precision.

use std::collections::BTreeMap;

use arrow::datatypes::{DataType, TimeUnit};
use sqlbabel_policy::policy::models::SessionValue;

use crate::results::main::load_session_defaults::load_session_defaults;
use crate::results::models::SessionDefaults;
use crate::verify::main::session_check::session_check;
use crate::verify::models::SessionCheck;
use crate::verify::tests::helpers::{
    DAY, NOON, clock_bound_problem, clock_case_problem, clock_members_reason,
    clock_readings_between, clock_session_case, clock_session_metadata, float_clock_problem,
    next_float, postgres_policy, shown_fragment, single_clock_problem,
};
use crate::verify::tests::test_types::{
    ClockBoundTestCase, ClockMembersTestCase, ClockSessionTestCase, ClockTestCase,
    CollationDefaultTestCase, FloatClockTestCase, MonetaryDefaultTestCase,
    SingleClockColumnTestCase,
};

#[test]
fn given_clock_values_when_checked_then_only_values_between_their_engines_readings_pass() {
    let zoned = DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into()));
    let naive = DataType::Timestamp(TimeUnit::Microsecond, None);
    let time = DataType::Time64(TimeUnit::Microsecond);
    let test_cases = [
        ClockTestCase {
            description: "a timestamp with time zone between each engine's own readings",
            column: ("TIMESTAMPTZ", zoned.clone(), Some(6)),
            recorded: (Some(NOON + 5), (NOON, NOON + 10)),
            replayed: (Some(NOON + 1_000_000), (NOON + 999_000, NOON + 1_001_000)),
            expected_problem: None,
        },
        ClockTestCase {
            description: "a value at each reading itself is between them",
            column: ("TIMESTAMPTZ", zoned.clone(), Some(6)),
            recorded: (Some(NOON), (NOON, NOON + 10)),
            replayed: (Some(NOON + 10), (NOON, NOON + 10)),
            expected_problem: None,
        },
        ClockTestCase {
            description: "a recorded value one microsecond before the reading before the query",
            column: ("TIMESTAMPTZ", zoned.clone(), Some(6)),
            recorded: (Some(NOON - 1), (NOON, NOON + 10)),
            replayed: (Some(NOON + 5), (NOON, NOON + 10)),
            expected_problem: Some("the recording's column 0: the value"),
        },
        ClockTestCase {
            description: "a replayed value one microsecond after the reading after the query",
            column: ("TIMESTAMPTZ", zoned.clone(), Some(6)),
            recorded: (Some(NOON + 5), (NOON, NOON + 10)),
            replayed: (Some(NOON + 11), (NOON, NOON + 10)),
            expected_problem: Some("the replay's column 0: the value"),
        },
        ClockTestCase {
            description: "a replayed value between the recording's readings but not the replay's own",
            column: ("TIMESTAMPTZ", zoned.clone(), Some(6)),
            recorded: (Some(NOON + 5), (NOON, NOON + 10)),
            replayed: (Some(NOON + 5), (NOON + 20, NOON + 30)),
            expected_problem: Some("the replay's column 0"),
        },
        ClockTestCase {
            description: "a timestamp(0) rounded up past the reading after, to the next whole second",
            column: ("TIMESTAMP", naive.clone(), Some(0)),
            recorded: (Some(NOON + 1_000_000), (NOON + 400_000, NOON + 600_000)),
            replayed: (Some(NOON), (NOON + 400_000, NOON + 600_000)),
            expected_problem: None,
        },
        ClockTestCase {
            description: "a timestamp(0) one second past the readings' rounded bound",
            column: ("TIMESTAMP", naive.clone(), Some(0)),
            recorded: (Some(NOON + 2_000_000), (NOON + 400_000, NOON + 600_000)),
            replayed: (Some(NOON), (NOON + 400_000, NOON + 600_000)),
            expected_problem: Some("the recording's column 0"),
        },
        ClockTestCase {
            description: "a timestamp(0) one second before the readings' rounded bound",
            column: ("TIMESTAMP", naive.clone(), Some(0)),
            recorded: (Some(NOON), (NOON + 400_000, NOON + 600_000)),
            replayed: (Some(NOON - 1_000_000), (NOON + 400_000, NOON + 600_000)),
            expected_problem: Some("the replay's column 0"),
        },
        ClockTestCase {
            description: "a replayed timestamp(0) holding microseconds within the readings",
            column: ("TIMESTAMP", naive.clone(), Some(0)),
            recorded: (Some(NOON), (NOON + 400_000, NOON + 600_000)),
            replayed: (Some(NOON + 500_000), (NOON + 400_000, NOON + 600_000)),
            expected_problem: Some("finer than the column's precision"),
        },
        ClockTestCase {
            description: "a recorded timestamp(3) holding microseconds within the readings",
            column: ("TIMESTAMPTZ", zoned.clone(), Some(3)),
            recorded: (Some(NOON + 5_001), (NOON, NOON + 10_000)),
            replayed: (Some(NOON + 5_000), (NOON, NOON + 10_000)),
            expected_problem: Some("the recording's column 0: the value"),
        },
        ClockTestCase {
            description: "a date, the readings on one day",
            column: ("DATE", DataType::Date32, None),
            recorded: (Some(NOON / DAY), (NOON, NOON + 10)),
            replayed: (Some(NOON / DAY), (NOON, NOON + 10)),
            expected_problem: None,
        },
        ClockTestCase {
            description: "a date the day after the readings",
            column: ("DATE", DataType::Date32, None),
            recorded: (Some(NOON / DAY + 1), (NOON, NOON + 10)),
            replayed: (Some(NOON / DAY), (NOON, NOON + 10)),
            expected_problem: Some("the recording's column 0"),
        },
        ClockTestCase {
            description: "a date the day before the readings",
            column: ("DATE", DataType::Date32, None),
            recorded: (Some(NOON / DAY), (NOON, NOON + 10)),
            replayed: (Some(NOON / DAY - 1), (NOON, NOON + 10)),
            expected_problem: Some("the replay's column 0"),
        },
        ClockTestCase {
            description: "a time of day between the readings",
            column: ("TIME", time.clone(), Some(6)),
            recorded: (Some(NOON % DAY + 5), (NOON, NOON + 10)),
            replayed: (Some(NOON % DAY + 10), (NOON, NOON + 10)),
            expected_problem: None,
        },
        ClockTestCase {
            description: "a time of day one microsecond past the reading after",
            column: ("TIME", time.clone(), Some(6)),
            recorded: (Some(NOON % DAY + 11), (NOON, NOON + 10)),
            replayed: (Some(NOON % DAY + 5), (NOON, NOON + 10)),
            expected_problem: Some("the recording's column 0"),
        },
        ClockTestCase {
            description: "readings that span midnight bound no time of day",
            column: ("TIME", time, Some(6)),
            recorded: (Some(5), (NOON + DAY / 2 - 10, NOON + DAY / 2 + 10)),
            replayed: (Some(5), (NOON + DAY / 2 - 10, NOON + DAY / 2 + 10)),
            expected_problem: Some("span midnight"),
        },
        ClockTestCase {
            description: "a NULL clock value",
            column: ("TIMESTAMPTZ", zoned.clone(), Some(6)),
            recorded: (None, (NOON, NOON + 10)),
            replayed: (None, (NOON, NOON + 10)),
            expected_problem: Some("a clock value is NULL"),
        },
        ClockTestCase {
            description: "a timestamp whose precision the recording does not know",
            column: ("TIMESTAMPTZ", zoned.clone(), None),
            recorded: (Some(NOON + 5), (NOON, NOON + 10)),
            replayed: (Some(NOON + 5), (NOON, NOON + 10)),
            expected_problem: Some("no known precision"),
        },
        ClockTestCase {
            description: "a recorded type no type equality admits beside the replayed one",
            column: ("TIMESTAMP", zoned, Some(6)),
            recorded: (Some(NOON + 5), (NOON, NOON + 10)),
            replayed: (Some(NOON + 5), (NOON, NOON + 10)),
            expected_problem: Some("no declared type equality"),
        },
    ];
    for test_case in &test_cases {
        let readings = Some(clock_readings_between(test_case.recorded.1));
        let problem = clock_case_problem(test_case, (readings, 1, "UTC"));
        assert_eq!(
            shown_fragment(problem.as_deref(), test_case.expected_problem),
            test_case.expected_problem,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_clock_case_missing_what_its_bound_needs_when_checked_then_it_fails() {
    let test_cases = [
        ClockBoundTestCase {
            description: "a timestamp between its readings",
            recorded_readings: true,
            replayed_count: 1,
            zone: "UTC",
            expected_problem: None,
        },
        ClockBoundTestCase {
            description: "a recording without readings",
            recorded_readings: false,
            replayed_count: 1,
            zone: "UTC",
            expected_problem: Some("no clock readings"),
        },
        ClockBoundTestCase {
            description: "a session zone other than UTC",
            recorded_readings: true,
            replayed_count: 1,
            zone: "Europe/Paris",
            expected_problem: Some("no clock bound reads the session zone"),
        },
        ClockBoundTestCase {
            description: "another column that differs",
            recorded_readings: true,
            replayed_count: 2,
            zone: "UTC",
            expected_problem: Some(""),
        },
    ];
    for test_case in &test_cases {
        let problem = clock_bound_problem(test_case);
        assert_eq!(
            shown_fragment(problem.as_deref(), test_case.expected_problem),
            test_case.expected_problem,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_result_whose_only_column_reads_the_clock_when_checked_then_its_bound_alone_decides() {
    let test_cases = [
        SingleClockColumnTestCase {
            description: "a replayed value within its readings",
            replayed: NOON + 7,
            expected_problem: None,
        },
        SingleClockColumnTestCase {
            description: "a replayed value one microsecond past its readings",
            replayed: NOON + 11,
            expected_problem: Some("the replay's column 0"),
        },
    ];
    for test_case in &test_cases {
        let problem = single_clock_problem(test_case.replayed);
        assert_eq!(
            shown_fragment(problem.as_deref(), test_case.expected_problem),
            test_case.expected_problem,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_float_limit_on_a_column_after_a_clock_column_when_checked_then_it_widens_only_that_column()
 {
    let test_cases = [
        FloatClockTestCase {
            description: "x, whose limit is one unit, one unit off",
            x: next_float(0.1),
            y: 0.2,
            expected_shown: true,
        },
        FloatClockTestCase {
            description: "y, which has no limit, one unit off",
            x: 0.1,
            y: next_float(0.2),
            expected_shown: false,
        },
    ];
    for test_case in &test_cases {
        assert_eq!(
            float_clock_problem(test_case.x, test_case.y).is_none(),
            test_case.expected_shown,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_clock_case_whose_zone_is_not_proven_utc_when_its_session_is_checked_then_it_fails() {
    let unproven = SessionCheck::Mismatch(
        "the clock case's recorded session is unproven, so its zone is unknown".to_owned(),
    );
    let not_utc = SessionCheck::Mismatch(
        "the clock case's profile pins no UTC zone, so its readings bound none of its values"
            .to_owned(),
    );
    let test_cases = [
        ClockSessionTestCase {
            description: "a clock case pinning UTC",
            clock: true,
            zone: (Some("UTC"), true),
            reported: Some("UTC"),
            expected_check: SessionCheck::Matches,
        },
        ClockSessionTestCase {
            description: "a clock case pinning Etc/UTC",
            clock: true,
            zone: (Some("Etc/UTC"), true),
            reported: Some("Etc/UTC"),
            expected_check: SessionCheck::Matches,
        },
        ClockSessionTestCase {
            description: "a clock case setting UTC",
            clock: true,
            zone: (Some("UTC"), false),
            reported: Some("UTC"),
            expected_check: SessionCheck::Matches,
        },
        ClockSessionTestCase {
            description: "a clock case pinning another zone",
            clock: true,
            zone: (Some("Europe/Paris"), true),
            reported: Some("Europe/Paris"),
            expected_check: not_utc.clone(),
        },
        ClockSessionTestCase {
            description: "a clock case setting another zone",
            clock: true,
            zone: (Some("Europe/Paris"), false),
            reported: Some("Europe/Paris"),
            expected_check: not_utc.clone(),
        },
        ClockSessionTestCase {
            description: "a clock case naming no zone",
            clock: true,
            zone: (None, true),
            reported: Some("UTC"),
            expected_check: not_utc,
        },
        ClockSessionTestCase {
            description: "a clock case recorded before pinning",
            clock: true,
            zone: (Some("UTC"), true),
            reported: None,
            expected_check: unproven,
        },
        ClockSessionTestCase {
            description: "a case without a clock bound recorded before pinning",
            clock: false,
            zone: (Some("UTC"), true),
            reported: None,
            expected_check: SessionCheck::Unproven,
        },
    ];
    for test_case in &test_cases {
        assert_eq!(
            session_check(
                &clock_session_case(test_case.clock, test_case.zone),
                &clock_session_metadata(test_case.reported),
                None
            ),
            test_case.expected_check,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_clock_case_judged_by_its_group_s_members_when_verified_then_it_fails_closed() {
    let test_cases = [
        ClockMembersTestCase {
            description: "a clock bound on a case judged by its group's members",
            clock: true,
            members: true,
            expected_clock_members_failure: true,
        },
        ClockMembersTestCase {
            description: "a clock bound on a case judged by its values",
            clock: true,
            members: false,
            expected_clock_members_failure: false,
        },
        ClockMembersTestCase {
            description: "a case judged by its group's members without a clock bound",
            clock: false,
            members: true,
            expected_clock_members_failure: false,
        },
    ];
    for test_case in &test_cases {
        let reason = clock_members_reason((test_case.clock, test_case.members));
        let clock_members_failure =
            reason.as_deref() == Some("no clock bound reads a case judged by its group's members");
        assert_eq!(
            clock_members_failure, test_case.expected_clock_members_failure,
            "{}: {reason:?}",
            test_case.description
        );
    }
}

#[test]
fn given_postgres_server_defaults_when_a_result_is_checked_then_only_a_c_lc_monetary_proves_it() {
    let policy = postgres_policy();
    let pinned = policy
        .session_profiles
        .get("pg-default-v1")
        .map(|profile| profile.pinned.clone())
        .expect("the PostgreSQL policy has the pg-default-v1 profile");
    let test_cases = [
        MonetaryDefaultTestCase {
            description: "money written as lc_monetary C writes it",
            lc_monetary: Some("C"),
            expected_matches: true,
        },
        MonetaryDefaultTestCase {
            description: "a server whose money follows another locale",
            lc_monetary: Some("de_DE.utf8"),
            expected_matches: false,
        },
        MonetaryDefaultTestCase {
            description: "defaults recorded before LC_MONETARY was read",
            lc_monetary: None,
            expected_matches: false,
        },
    ];
    for test_case in test_cases {
        let mut case = clock_session_case(false, (None, true));
        case.pinned_parameters.clone_from(&pinned);
        let mut parameters: std::collections::BTreeMap<String, String> = pinned
            .iter()
            .map(|(key, value)| (key.clone(), value.text()))
            .collect();
        parameters.remove("LC_MONETARY");
        parameters.extend(
            test_case
                .lc_monetary
                .map(|locale| ("LC_MONETARY".to_owned(), locale.to_owned())),
        );
        let defaults = SessionDefaults {
            format: 1,
            recorder: "r".to_owned(),
            recorded_at: "1970-01-01T00:00:00Z".to_owned(),
            parameters,
            parameters_sha256: String::new(),
            fixture_schema: std::collections::BTreeMap::new(),
        };
        let check = session_check(&case, &clock_session_metadata(None), Some(&defaults));
        assert_eq!(
            check == SessionCheck::Matches,
            test_case.expected_matches,
            "{}: {check:?}",
            test_case.description
        );
    }
}

#[test]
fn given_databricks_session_defaults_when_a_result_is_checked_then_only_binary_session_and_fixture_collations_prove_it()
 {
    let binary = || SessionValue::Text("UTF8_BINARY".to_owned());
    let mut case = clock_session_case(false, (None, true));
    case.pinned_parameters = BTreeMap::from([("COLLATION".to_owned(), binary())]);
    case.fixture_schema = BTreeMap::from([("DEFAULT_COLLATION".to_owned(), binary())]);
    let test_cases = [
        CollationDefaultTestCase {
            description: "a binary session and fixture schema",
            recorded: ("UTF8_BINARY", Some("UTF8_BINARY")),
            expected_check: "Matches",
        },
        CollationDefaultTestCase {
            description: "a session collating case-insensitively",
            recorded: ("UTF8_LCASE", Some("UTF8_BINARY")),
            expected_check: "the account default is UTF8_LCASE, not UTF8_BINARY",
        },
        CollationDefaultTestCase {
            description: "a fixture schema collating case-insensitively",
            recorded: ("UTF8_BINARY", Some("UTF8_LCASE")),
            expected_check: "fixture schema's DEFAULT_COLLATION as UTF8_LCASE, not UTF8_BINARY",
        },
        CollationDefaultTestCase {
            description: "defaults recorded before the fixture schema was read",
            recorded: ("UTF8_BINARY", None),
            expected_check: "fixture schema's DEFAULT_COLLATION as unrecorded, not UTF8_BINARY",
        },
    ];
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("session_defaults.json");
        let (session, schema) = test_case.recorded;
        let fixture: BTreeMap<&str, &str> = schema
            .map(|schema| ("DEFAULT_COLLATION", schema))
            .into_iter()
            .collect();
        let file = serde_json::json!({
            "format": 1,
            "recorder": "r",
            "recorded_at": "1970-01-01T00:00:00Z",
            "parameters": { "COLLATION": session },
            "parameters_sha256": "",
            "fixture_schema": fixture,
        });
        std::fs::write(&path, file.to_string()).expect("defaults written");
        let defaults = load_session_defaults(&path)
            .expect("the defaults file loads")
            .expect("the defaults file exists");

        let check = session_check(&case, &clock_session_metadata(None), Some(&defaults));

        assert!(
            format!("{check:?}").contains(test_case.expected_check),
            "{}: {check:?}",
            test_case.description
        );
    }
}
