//! The kinds of recorded SQLite errors, read from their result code and, for `SQLITE_ERROR`, their whole message.

use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::dialects::types::EvidenceProfile;
use crate::results::models::RecordedFailure;
use crate::sqlite::profile::main::sqlite_evidence::sqlite_evidence;
use crate::sqlite::profile::tests::test_types::FailureKindTestCase;

#[test]
fn given_a_recorded_sqlite_error_when_read_then_its_code_and_message_name_the_kind() {
    let test_cases = [
        FailureKindTestCase {
            description: "integer overflow, as sum and abs raise it, is a numeric overflow",
            code: 1,
            message: "integer overflow",
            expected_kind: Some(ErrorKind::NumericOverflow),
        },
        FailureKindTestCase {
            description: "text given to a percentile, which percentStep rejects, is an invalid argument",
            code: 1,
            message: "input to percentile_disc() is not numeric",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "the same message for a function not in the percentile family has no kind",
            code: 1,
            message: "input to sum() is not numeric",
            expected_kind: None,
        },
        FailureKindTestCase {
            description: "another SQLITE_ERROR message has no kind",
            code: 1,
            message: "no such function: nosuchfn",
            expected_kind: None,
        },
        FailureKindTestCase {
            description: "a string or blob past the length limit is an invalid argument",
            code: 18,
            message: "string or blob too big",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "a constraint error has no kind",
            code: 19,
            message: "integer overflow",
            expected_kind: None,
        },
    ];
    for test_case in test_cases {
        let failure = RecordedFailure {
            errno: Some(test_case.code),
            sqlstate: None,
            message: Some(test_case.message.to_owned()),
        };
        assert_eq!(
            sqlite_evidence().failure_kind(&failure),
            Some(test_case.expected_kind),
            "{}",
            test_case.description
        );
    }
}
