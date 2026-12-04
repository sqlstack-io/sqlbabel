//! The kinds of recorded PostgreSQL errors, read from their SQLSTATE and, for malformed input, the type read.

use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::dialects::types::EvidenceProfile;
use crate::postgres::profile::main::postgres_evidence::postgres_evidence;
use crate::postgres::profile::tests::test_types::FailureKindTestCase;
use crate::results::models::RecordedFailure;

#[test]
fn given_a_recorded_postgres_error_when_read_then_its_sqlstate_names_the_kind() {
    let test_cases = [
        FailureKindTestCase {
            description: "an invalid XML comment is an argument rejected",
            sqlstate: "2200S",
            message: "invalid XML comment",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "a zero-length string where a lexeme is needed is an argument rejected",
            sqlstate: "2200F",
            message: "lexeme array may not contain empty strings",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "malformed integer input is number text",
            sqlstate: "22P02",
            message: "invalid input syntax for type integer: \"1.5\"",
            expected_kind: Some(ErrorKind::NumberText),
        },
        FailureKindTestCase {
            description: "malformed boolean input is boolean text, not number text",
            sqlstate: "22P02",
            message: "invalid input syntax for type boolean: \"x\"",
            expected_kind: Some(ErrorKind::BooleanText),
        },
        FailureKindTestCase {
            description: "malformed input of a type no kind is known for has no kind",
            sqlstate: "22P02",
            message: "invalid input syntax for type bit: \"2\"",
            expected_kind: None,
        },
        FailureKindTestCase {
            description: "malformed json input, whose message quotes no input, is a JSON parse error",
            sqlstate: "22P02",
            message: "invalid input syntax for type json",
            expected_kind: Some(ErrorKind::JsonParse),
        },
        FailureKindTestCase {
            description: "a jsonb path's key that is no integer where the edit reaches an array is an argument rejected, though its SQLSTATE is malformed input",
            sqlstate: "22P02",
            message: "path element at position 2 is not an integer: \"x\"",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "array text array_in cannot read is an argument rejected, though its SQLSTATE is malformed input",
            sqlstate: "22P02",
            message: "malformed array literal: \"{1,,2}\"",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "text that is no label of an enum type is an argument rejected, though its SQLSTATE is malformed input",
            sqlstate: "22P02",
            message: "invalid input value for enum mood: \"meh\"",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "malformed network address input is an argument rejected",
            sqlstate: "22P02",
            message: "invalid input syntax for type inet: \"300.1.1.1\"",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "cidr text with bits set right of its mask is an argument rejected, though its message names no type",
            sqlstate: "22P02",
            message: "invalid cidr value: \"10.1/8\"",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "range text the range reader cannot read is an argument rejected, though its SQLSTATE is malformed input",
            sqlstate: "22P02",
            message: "malformed range literal: \"[1,5\"",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "a data exception, such as range bounds out of order, is an argument rejected",
            sqlstate: "22000",
            message: "range lower bound must be less than or equal to range upper bound",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "malformed geometric input is an argument rejected",
            sqlstate: "22P02",
            message: "invalid input syntax for type point: \"nothing\"",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "a line whose A and B are both zero is an argument rejected, though its message names no type",
            sqlstate: "22P02",
            message: "invalid line specification: A and B cannot both be zero",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "jsonb_path_match of a path selecting no single boolean is an argument rejected",
            sqlstate: "22038",
            message: "single boolean result is expected",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "a NULL object key is an argument the JSON builders reject",
            sqlstate: "22004",
            message: "null value not allowed for object key",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "malformed date input names its type under the date and time SQLSTATE",
            sqlstate: "22007",
            message: "invalid input syntax for type date: \"abc\"",
            expected_kind: Some(ErrorKind::DateText),
        },
        FailureKindTestCase {
            description: "a date field out of range is date text, whatever type read it",
            sqlstate: "22008",
            message: "date/time field value out of range: \"2024-13-01 00:00\"",
            expected_kind: Some(ErrorKind::DateText),
        },
        FailureKindTestCase {
            description: "text a to_date template reads no number from where it reads one is date text, though its SQLSTATE names no type",
            sqlstate: "22007",
            message: "invalid value \"a0\" for \"MM\"",
            expected_kind: Some(ErrorKind::DateText),
        },
        FailureKindTestCase {
            description: "text too short for a template field read to its width is date text",
            sqlstate: "22007",
            message: "source string too short for \"MM\" formatting field",
            expected_kind: Some(ErrorKind::DateText),
        },
        FailureKindTestCase {
            description: "one template field read twice with two values is date text",
            sqlstate: "22007",
            message: "conflicting values for \"YYYY\" field in formatting string",
            expected_kind: Some(ErrorKind::DateText),
        },
        FailureKindTestCase {
            description: "a template field's number beyond an integer is date text, not an overflow, though its SQLSTATE is a range",
            sqlstate: "22008",
            message: "value for \"YYYY\" in source string is out of range",
            expected_kind: Some(ErrorKind::DateText),
        },
        FailureKindTestCase {
            description: "a date result beyond the type is an overflow",
            sqlstate: "22008",
            message: "date out of range",
            expected_kind: Some(ErrorKind::NumericOverflow),
        },
        FailureKindTestCase {
            description: "a date_bin stride of no length is a rejected argument under the range SQLSTATE",
            sqlstate: "22008",
            message: "stride must be greater than zero",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "a date_bin stride with months is a rejected argument under the unsupported-feature SQLSTATE",
            sqlstate: "0A000",
            message: "timestamps cannot be binned into intervals containing months or years",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "json_to_record of a value with no column definition list is a rejected argument",
            sqlstate: "0A000",
            message: "could not determine row type for result of json_to_record",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "another unsupported feature has no kind",
            sqlstate: "0A000",
            message: "cannot use RETURNING with views",
            expected_kind: None,
        },
        FailureKindTestCase {
            description: "a time's fields make_time rejects are time text",
            sqlstate: "22008",
            message: "time field value out of range: 25:00:00",
            expected_kind: Some(ErrorKind::TimeText),
        },
        FailureKindTestCase {
            description: "another date and time range error has no kind",
            sqlstate: "22008",
            message: "time zone displacement out of range",
            expected_kind: None,
        },
        FailureKindTestCase {
            description: "a division by zero",
            sqlstate: "22012",
            message: "division by zero",
            expected_kind: Some(ErrorKind::DivisionByZero),
        },
        FailureKindTestCase {
            description: "an out-of-range integer is an overflow",
            sqlstate: "22003",
            message: "integer out of range",
            expected_kind: Some(ErrorKind::NumericOverflow),
        },
        FailureKindTestCase {
            description: "a duplicate key is a constraint violation",
            sqlstate: "23505",
            message: "duplicate key value violates unique constraint \"k\"",
            expected_kind: Some(ErrorKind::ConstraintViolation),
        },
        FailureKindTestCase {
            description: "a NULL in a NOT NULL column is a constraint violation",
            sqlstate: "23502",
            message: "null value in column \"a\" of relation \"t\" violates not-null constraint",
            expected_kind: Some(ErrorKind::ConstraintViolation),
        },
        FailureKindTestCase {
            description: "a foreign key violation, which no receipt has needed, has no kind",
            sqlstate: "23503",
            message: "insert or update on table \"t\" violates foreign key constraint \"t_a_fkey\"",
            expected_kind: None,
        },
        FailureKindTestCase {
            description: "a CHECK violation, which no receipt has needed, has no kind",
            sqlstate: "23514",
            message: "new row for relation \"t\" violates check constraint \"t_a_check\"",
            expected_kind: None,
        },
        FailureKindTestCase {
            description: "a reference to a relation the clause cannot read is a compilation error",
            sqlstate: "42P01",
            message: "invalid reference to FROM-clause entry for table \"d\"",
            expected_kind: Some(ErrorKind::Compilation),
        },
        FailureKindTestCase {
            description: "an unknown SQLSTATE has no kind",
            sqlstate: "42883",
            message: "operator does not exist: text + integer",
            expected_kind: None,
        },
    ];
    for test_case in test_cases {
        let failure = RecordedFailure {
            environment: None,
            errno: None,
            sqlstate: Some(test_case.sqlstate.to_owned()),
            message: Some(test_case.message.to_owned()),
        };
        assert_eq!(
            postgres_evidence().failure_kind(&failure),
            Some(test_case.expected_kind),
            "{}",
            test_case.description
        );
    }
}
