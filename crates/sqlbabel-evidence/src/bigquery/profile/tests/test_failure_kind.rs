//! The kinds of recorded BigQuery errors: a dry-run refusal does not compile, and a runtime error's message start names its kind.

use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::bigquery::profile::main::bigquery_evidence::bigquery_evidence;
use crate::bigquery::profile::tests::test_types::FailureKindTestCase;
use crate::dialects::types::EvidenceProfile;
use crate::results::models::RecordedFailure;

#[test]
fn given_a_recorded_bigquery_error_when_read_then_its_reason_and_message_start_name_the_kind() {
    let test_cases = [
        FailureKindTestCase {
            description: "an error the dry run raised does not compile, whatever its message",
            reason: "dryRun",
            message: "division by zero: 1 / 0",
            expected_kind: Some(ErrorKind::Compilation),
        },
        FailureKindTestCase {
            description: "integer division by zero at run time is a division by zero",
            reason: "invalidQuery",
            message: "division by zero: MOD(1, 0)",
            expected_kind: Some(ErrorKind::DivisionByZero),
        },
        FailureKindTestCase {
            description: "INT64 overflow is a numeric overflow",
            reason: "invalidQuery",
            message: "Integer Overflow",
            expected_kind: Some(ErrorKind::NumericOverflow),
        },
        FailureKindTestCase {
            description: "a SUM leaving INT64 is a numeric overflow, though its message starts with the aggregate",
            reason: "invalidQuery",
            message: "Error in SUM aggregation: integer overflow",
            expected_kind: Some(ErrorKind::NumericOverflow),
        },
        FailureKindTestCase {
            description: "a running average can overflow between finite values",
            reason: "invalidQuery",
            message: "Error in AVERAGE aggregation: floating point overflow",
            expected_kind: Some(ErrorKind::NumericOverflow),
        },
        FailureKindTestCase {
            description: "a temporary JavaScript function throwing DuckDB's out-of-range error is a numeric overflow, after the Error: JavaScript prints",
            reason: "invalidQuery",
            message: "Error: Out of Range Error: lcm value is out of range at sqlbabel_lcm(INT64, INT64) line 20, columns 36-37",
            expected_kind: Some(ErrorKind::NumericOverflow),
        },
        FailureKindTestCase {
            description: "a strict JSON transform cannot find a required field",
            reason: "invalidQuery",
            message: r#"Error: Invalid Input Error: Object {} does not have key "a" at sqlbabel_json_transform"#,
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "an array position beyond the array is an invalid argument",
            reason: "invalidQuery",
            message: "Array index 3 is out of bounds (overflow)",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "FLOAT64 overflow is a numeric overflow",
            reason: "invalidQuery",
            message: "double overflow: 1e+308 * 10",
            expected_kind: Some(ErrorKind::NumericOverflow),
        },
        FailureKindTestCase {
            description: "LN of zero is an invalid argument",
            reason: "invalidQuery",
            message: "Floating point error in function: LN(0)",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "a MERGE or UPDATE whose source matches one target row twice is an invalid argument, as DuckDB's MERGE",
            reason: "invalidQuery",
            message: "UPDATE/MERGE must match at most one source row for each target row",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "the unbin guard's raise, worded as DuckDB's, is an invalid argument",
            reason: "invalidQuery",
            message: "Invalid Input Error: Invalid input for binary digit",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "the to_base guard's raise, worded as DuckDB's, is an invalid argument",
            reason: "invalidQuery",
            message: "Invalid Input Error: 'to_base' number must be greater than or equal to 0",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "the vector functions' NULL element guard, worded as DuckDB's, is an invalid argument",
            reason: "invalidQuery",
            message: "Invalid Input Error: a vector function argument can not contain NULL values",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "the vector functions' length guard, worded as DuckDB's, is an invalid argument",
            reason: "invalidQuery",
            message: "Invalid Input Error: list dimensions must be equal",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "the array cast's length guard, worded as DuckDB's, is an invalid argument",
            reason: "invalidQuery",
            message: "Conversion Error: Cannot cast list with length other than the array size",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "time_bucket's guard on a width that is not positive, worded as DuckDB's, is an invalid argument",
            reason: "invalidQuery",
            message: "Not implemented Error: Period must be greater than 0",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "time_bucket's guard on a TIMESTAMPTZ width mixing days with time, worded as DuckDB's, is an invalid argument",
            reason: "invalidQuery",
            message: "Not implemented Error: Day intervals cannot have time component",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "time_bucket's guard on a width mixing months with days, worded as DuckDB's, is an invalid argument",
            reason: "invalidQuery",
            message: "Not implemented Error: Month intervals cannot have day or time component",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "a known message that does not start the text has no kind",
            reason: "invalidQuery",
            message: "error: division by zero",
            expected_kind: None,
        },
        FailureKindTestCase {
            description: "a STRING longer than its column's length violates a constraint",
            reason: "invalidQuery",
            message: "Field s: STRING(3) has maximum length 3 but got a value with length 4",
            expected_kind: Some(ErrorKind::ConstraintViolation),
        },
        FailureKindTestCase {
            description: "a NUMERIC beyond its column's precision and scale violates a constraint",
            reason: "invalidQuery",
            message: "Field n: NUMERIC(5, 2) has precision 5 and scale 2 but got a value that is not in range of [-999.99, 999.99]",
            expected_kind: Some(ErrorKind::ConstraintViolation),
        },
        FailureKindTestCase {
            description: "another error starting with Field, of a column changing type, has no kind",
            reason: "invalidQuery",
            message: "Field a has changed type from INTEGER to STRING",
            expected_kind: None,
        },
        FailureKindTestCase {
            description: "an error of a struct field whose name holds the limit's words has no kind",
            reason: "invalidQuery",
            message: "Field s: STRUCT<x STRING(3) has maximum length 3> is missing",
            expected_kind: None,
        },
        FailureKindTestCase {
            description: "another runtime message has no kind",
            reason: "invalidQuery",
            message: "Resources exceeded during query execution",
            expected_kind: None,
        },
    ];
    for test_case in test_cases {
        let failure = RecordedFailure {
            errno: None,
            sqlstate: Some(test_case.reason.to_owned()),
            message: Some(test_case.message.to_owned()),
            environment: None,
        };
        assert_eq!(
            bigquery_evidence().failure_kind(&failure),
            Some(test_case.expected_kind),
            "{}",
            test_case.description
        );
    }
}
