//! The kinds of recorded PostgreSQL errors, read from their SQLSTATE and, for malformed input, the type read.

use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::dialects::types::EvidenceProfile;
use crate::postgres::profile::main::postgres_evidence::postgres_evidence;
use crate::results::models::RecordedFailure;

#[test]
fn given_a_recorded_postgres_error_when_read_then_its_sqlstate_names_the_kind() {
    let test_cases: [(&str, &str, &str, Option<ErrorKind>); 6] = [
        (
            "malformed integer input is number text",
            "22P02",
            "invalid input syntax for type integer: \"1.5\"",
            Some(ErrorKind::NumberText),
        ),
        (
            "malformed boolean input is boolean text, not number text",
            "22P02",
            "invalid input syntax for type boolean: \"x\"",
            Some(ErrorKind::BooleanText),
        ),
        (
            "malformed input of a type no kind is known for has no kind",
            "22P02",
            "invalid input syntax for type bit: \"2\"",
            None,
        ),
        (
            "a division by zero",
            "22012",
            "division by zero",
            Some(ErrorKind::DivisionByZero),
        ),
        (
            "an out-of-range integer is an overflow",
            "22003",
            "integer out of range",
            Some(ErrorKind::NumericOverflow),
        ),
        (
            "an unknown SQLSTATE has no kind",
            "42883",
            "operator does not exist: text + integer",
            None,
        ),
    ];
    for (description, sqlstate, message, expected) in test_cases {
        let failure = RecordedFailure {
            errno: None,
            sqlstate: Some(sqlstate.to_owned()),
            message: Some(message.to_owned()),
        };
        assert_eq!(
            postgres_evidence().failure_kind(&failure),
            Some(expected),
            "{description}"
        );
    }
}
