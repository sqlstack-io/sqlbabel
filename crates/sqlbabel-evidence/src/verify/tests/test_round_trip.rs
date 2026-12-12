use crate::verify::tests::helpers::{
    TAMPERED_CANONICAL, TAMPERED_CASE, TAMPERED_TYPING, arrow_edited, defaults_with, errored,
    errored_by_environment, failure_reasons, pinned_value_changed, recorded_before_pinning,
    recorded_by_duckdb, round_trip, round_trip_converted, round_trip_with_defaults, untouched,
    value_changed, values_dropped,
};
use crate::verify::tests::test_types::{
    ClaimedTypeTestCase, ClaimingTypesForTests, RaisingForTests, RoundTrip, RoundTripTestCase,
    SessionTestCase, SourceEngineTestCase,
};

#[test]
fn given_duckdb_stand_in_results_when_verifying_then_only_untampered_results_pass() {
    let test_cases = [
        RoundTripTestCase {
            description: "pending, stand-in recording and replay agree",
            tampered: TAMPERED_CASE,
            tampering: untouched,
            expected_round_trip: RoundTrip {
                pending_before: 5,
                pending_after: 0,
                unproven_sessions: 0,
                verdicts: vec![
                    "passed".to_owned(),
                    "passed".to_owned(),
                    "typed".to_owned(),
                    "passed".to_owned(),
                ],
            },
        },
        RoundTripTestCase {
            description: "a changed value with a consistent Arrow hash fails the comparison",
            tampered: TAMPERED_CASE,
            tampering: value_changed,
            expected_round_trip: RoundTrip {
                pending_before: 5,
                pending_after: 0,
                unproven_sessions: 0,
                verdicts: vec![
                    "failed".to_owned(),
                    "passed".to_owned(),
                    "typed".to_owned(),
                    "passed".to_owned(),
                ],
            },
        },
        RoundTripTestCase {
            description: "a conversion case recorded without values fails",
            tampered: TAMPERED_CASE,
            tampering: values_dropped,
            expected_round_trip: RoundTrip {
                pending_before: 5,
                pending_after: 0,
                unproven_sessions: 0,
                verdicts: vec![
                    "failed".to_owned(),
                    "passed".to_owned(),
                    "typed".to_owned(),
                    "passed".to_owned(),
                ],
            },
        },
        RoundTripTestCase {
            description: "a case recorded as the case's own warehouse error, where DuckDB returns rows, fails",
            tampered: TAMPERED_CASE,
            tampering: errored,
            expected_round_trip: RoundTrip {
                pending_before: 5,
                pending_after: 0,
                unproven_sessions: 0,
                verdicts: vec![
                    "failed".to_owned(),
                    "passed".to_owned(),
                    "typed".to_owned(),
                    "passed".to_owned(),
                ],
            },
        },
        RoundTripTestCase {
            description: "a case recorded as an error answering its environment is unproven, neither passing nor failing",
            tampered: TAMPERED_CASE,
            tampering: errored_by_environment,
            expected_round_trip: RoundTrip {
                pending_before: 5,
                pending_after: 0,
                unproven_sessions: 0,
                verdicts: vec![
                    "unproven".to_owned(),
                    "passed".to_owned(),
                    "typed".to_owned(),
                    "passed".to_owned(),
                ],
            },
        },
        RoundTripTestCase {
            description: "a typing case recorded as an error answering its environment is unproven, not failed",
            tampered: TAMPERED_TYPING,
            tampering: errored_by_environment,
            expected_round_trip: RoundTrip {
                pending_before: 5,
                pending_after: 0,
                unproven_sessions: 0,
                verdicts: vec![
                    "passed".to_owned(),
                    "passed".to_owned(),
                    "unproven".to_owned(),
                    "passed".to_owned(),
                ],
            },
        },
        RoundTripTestCase {
            description: "an equivalence whose canonical spelling recorded an error answering its environment is unproven",
            tampered: TAMPERED_CANONICAL,
            tampering: errored_by_environment,
            expected_round_trip: RoundTrip {
                pending_before: 5,
                pending_after: 0,
                unproven_sessions: 0,
                verdicts: vec![
                    "passed".to_owned(),
                    "passed".to_owned(),
                    "typed".to_owned(),
                    "unproven".to_owned(),
                ],
            },
        },
        RoundTripTestCase {
            description: "a typing case recorded as a warehouse error fails",
            tampered: TAMPERED_TYPING,
            tampering: errored,
            expected_round_trip: RoundTrip {
                pending_before: 5,
                pending_after: 0,
                unproven_sessions: 0,
                verdicts: vec![
                    "passed".to_owned(),
                    "passed".to_owned(),
                    "failed".to_owned(),
                    "passed".to_owned(),
                ],
            },
        },
        RoundTripTestCase {
            description: "an Arrow file edited after recording fails the integrity check",
            tampered: TAMPERED_CASE,
            tampering: arrow_edited,
            expected_round_trip: RoundTrip {
                pending_before: 5,
                pending_after: 0,
                unproven_sessions: 0,
                verdicts: vec![
                    "failed".to_owned(),
                    "passed".to_owned(),
                    "typed".to_owned(),
                    "passed".to_owned(),
                ],
            },
        },
        RoundTripTestCase {
            description: "an equivalence whose canonical spelling recorded another value fails",
            tampered: TAMPERED_CANONICAL,
            tampering: value_changed,
            expected_round_trip: RoundTrip {
                pending_before: 5,
                pending_after: 0,
                unproven_sessions: 0,
                verdicts: vec![
                    "passed".to_owned(),
                    "passed".to_owned(),
                    "typed".to_owned(),
                    "failed".to_owned(),
                ],
            },
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            round_trip(test_case.tampering, test_case.tampered),
            test_case.expected_round_trip,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_recorded_session_parameters_when_verifying_then_only_the_profile_s_values_pass() {
    let round_trip_of = |first: &str, unproven_sessions: usize| RoundTrip {
        pending_before: 5,
        pending_after: 0,
        unproven_sessions,
        verdicts: vec![
            first.to_owned(),
            "passed".to_owned(),
            "typed".to_owned(),
            "passed".to_owned(),
        ],
    };
    let test_cases = [
        SessionTestCase {
            description: "a pinned parameter recorded with another value fails",
            tampering: pinned_value_changed,
            defaults: None,
            expected_round_trip: round_trip_of("failed", 0),
        },
        SessionTestCase {
            description: "a result recorded before pinning without recorded defaults is unproven",
            tampering: recorded_before_pinning,
            defaults: None,
            expected_round_trip: round_trip_of("passed", 1),
        },
        SessionTestCase {
            description: "a result recorded before pinning passes when the account defaults match",
            tampering: recorded_before_pinning,
            defaults: Some(defaults_with(("YYYY-MM-DD", "UTC"))),
            expected_round_trip: round_trip_of("passed", 0),
        },
        SessionTestCase {
            description: "a result recorded before pinning fails when an account default differs",
            tampering: recorded_before_pinning,
            defaults: Some(defaults_with(("DD/MM/YYYY", "UTC"))),
            expected_round_trip: round_trip_of("failed", 0),
        },
        SessionTestCase {
            description: "an account default of Etc/UTC proves a session pinned to UTC",
            tampering: recorded_before_pinning,
            defaults: Some(defaults_with(("YYYY-MM-DD", "Etc/UTC"))),
            expected_round_trip: round_trip_of("passed", 0),
        },
        SessionTestCase {
            description: "an account default in another zone does not prove a session pinned to UTC",
            tampering: recorded_before_pinning,
            defaults: Some(defaults_with(("YYYY-MM-DD", "Etc/GMT+1"))),
            expected_round_trip: round_trip_of("failed", 0),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            round_trip_with_defaults((test_case.tampering, TAMPERED_CASE), test_case.defaults),
            test_case.expected_round_trip,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_converter_claiming_source_types_when_verifying_then_a_type_the_recording_does_not_name_fails()
 {
    // The stand-in recording names its column FIXED, Snowflake's decimal.
    let test_cases = [
        ClaimedTypeTestCase {
            description: "the conversion claims text where the recording has FIXED",
            claimed: "TEXT",
            expected_verdict: "failed",
        },
        ClaimedTypeTestCase {
            description: "the conversion claims the FIXED the recording has",
            claimed: "FIXED",
            expected_verdict: "passed",
        },
    ];
    for test_case in test_cases {
        let converter = ClaimingTypesForTests {
            reference: TAMPERED_CASE,
            claimed: test_case.claimed,
        };
        let round_trip = round_trip_converted((untouched, TAMPERED_CASE), None, &converter);
        assert_eq!(
            round_trip.verdicts,
            vec![
                test_case.expected_verdict.to_owned(),
                "passed".to_owned(),
                "typed".to_owned(),
                "passed".to_owned(),
            ],
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_rows_another_engine_recorded_when_duckdb_raises_then_the_failure_names_that_engine() {
    let test_cases = [
        SourceEngineTestCase {
            description: "a Snowflake recording",
            tampering: untouched,
            expected_reason: "Snowflake returned rows, but DuckDB failed",
        },
        SourceEngineTestCase {
            description: "a DuckDB recording, as the reverse arm makes",
            tampering: recorded_by_duckdb,
            expected_reason: "DuckDB returned rows, but DuckDB failed",
        },
    ];
    let converter = RaisingForTests {
        reference: TAMPERED_CASE,
    };
    for test_case in test_cases {
        let reasons = failure_reasons((test_case.tampering, TAMPERED_CASE), &converter);

        assert!(
            matches!(reasons.as_slice(), [reason] if reason.starts_with(test_case.expected_reason)),
            "{}: {reasons:?}",
            test_case.description
        );
    }
}
