use sqlbabel_evidence::verify::models::ErrorCheck;
use sqlbabel_policy::policy::models::EvidenceDialect;

use crate::cli::_helpers::verify_command::{error_note, recording_engine};
use crate::cli::tests::test_types::{ErrorNoteTestCase, RecordingEngineTestCase};

#[test]
fn given_an_error_the_taxonomy_does_not_know_when_noting_it_then_the_recording_engine_is_named() {
    let test_cases = [
        ErrorNoteTestCase {
            description: "a BigQuery error is BigQuery's",
            check: ErrorCheck::UnknownSnowflakeError {
                errno: Some(0),
                sqlstate: Some("invalidQuery".to_owned()),
            },
            dialect: "BigQuery",
            expected_note: "; error check: BigQuery error 0 (SQLSTATE invalidQuery) is not in the taxonomy",
        },
        ErrorNoteTestCase {
            description: "a Snowflake error is still Snowflake's",
            check: ErrorCheck::UnknownSnowflakeError {
                errno: Some(100_051),
                sqlstate: Some("22012".to_owned()),
            },
            dialect: "Snowflake",
            expected_note: "; error check: Snowflake error 100051 (SQLSTATE 22012) is not in the taxonomy",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            error_note(&test_case.check, test_case.dialect),
            test_case.expected_note,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_policy_when_naming_its_recording_engine_then_duckdb_cases_name_bigquery() {
    let test_cases = [
        RecordingEngineTestCase {
            description: "DuckDB's cases convert to BigQuery and are recorded there",
            dialect: EvidenceDialect::Duckdb,
            expected_engine: "BigQuery",
        },
        RecordingEngineTestCase {
            description: "BigQuery's cases are recorded on BigQuery",
            dialect: EvidenceDialect::Bigquery,
            expected_engine: "BigQuery",
        },
        RecordingEngineTestCase {
            description: "PostgreSQL's cases are recorded on PostgreSQL",
            dialect: EvidenceDialect::Postgres,
            expected_engine: "PostgreSQL",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            recording_engine(&sqlbabel_policy::policy::models::Policy {
                source_dialect: test_case.dialect,
                ..Default::default()
            }),
            test_case.expected_engine,
            "{}",
            test_case.description
        );
    }
}
