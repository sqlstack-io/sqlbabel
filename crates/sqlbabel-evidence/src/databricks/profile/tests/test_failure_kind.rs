//! The kinds of recorded Databricks errors, read from their error class.

use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::databricks::profile::main::databricks_evidence::databricks_evidence;
use crate::databricks::profile::tests::test_types::FailureKindTestCase;
use crate::dialects::types::EvidenceProfile;
use crate::results::models::RecordedFailure;

#[test]
fn given_a_recorded_databricks_error_when_read_then_its_class_names_the_kind() {
    let test_cases = [
        FailureKindTestCase {
            description: "a malformed cast to INT is number text",
            message: Some(
                "[CAST_INVALID_INPUT] The value 'x' of the type \"STRING\" cannot be cast to \"INT\" because it is malformed.",
            ),
            expected_kind: Some(ErrorKind::NumberText),
        },
        FailureKindTestCase {
            description: "a malformed cast to TIMESTAMP_NTZ is timestamp text, not date text",
            message: Some(
                "[CAST_INVALID_INPUT] The value 'x' of the type \"STRING\" cannot be cast to \"TIMESTAMP_NTZ\" because it is malformed.",
            ),
            expected_kind: Some(ErrorKind::TimestampText),
        },
        FailureKindTestCase {
            description: "a remainder by zero is a division by zero",
            message: Some("[REMAINDER_BY_ZERO] Remainder by zero. SQLSTATE: 22012"),
            expected_kind: Some(ErrorKind::DivisionByZero),
        },
        FailureKindTestCase {
            description: "a class with a subclass reads by its class",
            message: Some("[ARITHMETIC_OVERFLOW.WITH_SUGGESTION] overflow. SQLSTATE: 22003"),
            expected_kind: Some(ErrorKind::NumericOverflow),
        },
        FailureKindTestCase {
            description: "an index of 0 is an invalid argument",
            message: Some(
                "[INVALID_INDEX_OF_ZERO] The index 0 is invalid. An index shall be either < 0 or > 0 (the first element has index 1). SQLSTATE: 22003",
            ),
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "an ELEMENT_AT index out of bounds is an invalid argument, not an overflow",
            message: Some(
                "[INVALID_ARRAY_INDEX_IN_ELEMENT_AT] The index -7 is out of bounds. The array has 3 elements. SQLSTATE: 22003",
            ),
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "a date field out of bounds is an invalid argument",
            message: Some(
                "[DATETIME_FIELD_OUT_OF_BOUNDS.WITHOUT_SUGGESTION] Invalid value for MonthOfYear (valid values 1 - 12): -7.  SQLSTATE: 22023",
            ),
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "a malformed cast to TIME is time text, not timestamp text",
            message: Some(
                "[CAST_INVALID_INPUT] The value 'x' of the type \"STRING\" cannot be cast to \"TIME(6)\" because it is malformed.",
            ),
            expected_kind: Some(ErrorKind::TimeText),
        },
        FailureKindTestCase {
            description: "text no time format reads is time text",
            message: Some(
                "[CANNOT_PARSE_TIME] The input string 'Spark SQL' cannot be parsed to a TIME value because it does not match to the datetime format 'HH:mm:ss.SSSSSS'. SQLSTATE: 22010",
            ),
            expected_kind: Some(ErrorKind::TimeText),
        },
        FailureKindTestCase {
            description: "text no timestamp format reads is timestamp text, not time text",
            message: Some(
                "[CANNOT_PARSE_TIMESTAMP] Unable to parse '-7' as timestamp: Unix timestamp must be non-negative. SQLSTATE: 22007",
            ),
            expected_kind: Some(ErrorKind::TimestampText),
        },
        FailureKindTestCase {
            description: "an interval whose fields overflow is a numeric overflow",
            message: Some(
                "[INTERVAL_ARITHMETIC_OVERFLOW] Integer overflow while operating with intervals. SQLSTATE: 22015",
            ),
            expected_kind: Some(ErrorKind::NumericOverflow),
        },
        FailureKindTestCase {
            description: "a zone name no zone has is an invalid argument",
            message: Some(
                "[INVALID_TIMEZONE] The timezone: x is invalid. The timezone must be either a region-based zone ID or a zone offset. SQLSTATE: 22009",
            ),
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "a LIKE pattern whose escape Databricks rejects is an invalid argument, by its class before the subclass",
            message: Some(
                "[INVALID_FORMAT.ESC_IN_THE_MIDDLE] The format is invalid: 'a\\\\b'. The escape character is not allowed to precede 'b'. SQLSTATE: 42601",
            ),
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "a class no kind is known for",
            message: Some("[H3_INVALID_CELL_ID] -7 is not a valid H3 cell ID SQLSTATE: 22023"),
            expected_kind: None,
        },
        FailureKindTestCase {
            description: "an error recorded without its message",
            message: None,
            expected_kind: None,
        },
    ];
    for test_case in test_cases {
        let failure = RecordedFailure {
            errno: None,
            sqlstate: Some("22000".to_owned()),
            message: test_case.message.map(str::to_owned),
        };
        assert_eq!(
            databricks_evidence().failure_kind(&failure),
            Some(test_case.expected_kind),
            "{}",
            test_case.description
        );
    }
}
