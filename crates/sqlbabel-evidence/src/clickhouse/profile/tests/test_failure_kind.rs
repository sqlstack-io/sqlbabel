//! The kinds of recorded ClickHouse errors, read from their code and, for text a type does not read, the type the message names.

use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::clickhouse::profile::tests::helpers::failure_kind;
use crate::clickhouse::profile::tests::test_types::FailureKindTestCase;

#[test]
fn given_a_recorded_clickhouse_error_when_read_then_its_code_names_the_kind() {
    let test_cases = [
        FailureKindTestCase {
            description: "a division by zero",
            code: 153,
            message: "Division by zero",
            expected_kind: Some(ErrorKind::DivisionByZero),
        },
        FailureKindTestCase {
            description: "a number with a sign its unsigned type lacks is number text",
            code: 72,
            message: "Unsigned type must not contain '-' symbol: Cannot parse UInt8 from String",
            expected_kind: Some(ErrorKind::NumberText),
        },
        FailureKindTestCase {
            description: "unparsed number text is number text",
            code: 27,
            message: "Cannot parse input",
            expected_kind: Some(ErrorKind::NumberText),
        },
        FailureKindTestCase {
            description: "a date too short is date text",
            code: 38,
            message: "Cannot parse date: value is too short: Cannot parse Date from String",
            expected_kind: Some(ErrorKind::DateText),
        },
        FailureKindTestCase {
            description: "a datetime ClickHouse does not read is timestamp text",
            code: 41,
            message: "Cannot parse datetime: Cannot parse DateTime from String",
            expected_kind: Some(ErrorKind::TimestampText),
        },
        FailureKindTestCase {
            description: "a value accurateCast cannot convert is an overflow",
            code: 70,
            message: "Value in column Int8 cannot be safely converted into type UInt8",
            expected_kind: Some(ErrorKind::NumericOverflow),
        },
        FailureKindTestCase {
            description: "a decimal overflow",
            code: 407,
            message: "Decimal convert overflow. Float is out of Decimal range",
            expected_kind: Some(ErrorKind::NumericOverflow),
        },
        FailureKindTestCase {
            description: "a value out of its type's range",
            code: 321,
            message: "Value is out of range",
            expected_kind: Some(ErrorKind::NumericOverflow),
        },
        FailureKindTestCase {
            description: "an argument out of bound",
            code: 69,
            message: "Scale 20 is out of bounds (max scale: 9)",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "a bad argument",
            code: 36,
            message: "Bad arguments",
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "argument types a function does not take are a compilation error",
            code: 43,
            message: "Illegal types String and UInt8 of arguments of function plus",
            expected_kind: Some(ErrorKind::Compilation),
        },
        FailureKindTestCase {
            description: "an unknown function is a compilation error",
            code: 46,
            message: "Function with name `nosuchfn` does not exist.",
            expected_kind: Some(ErrorKind::Compilation),
        },
        FailureKindTestCase {
            description: "a syntax error is a compilation error",
            code: 62,
            message: "Syntax error: failed at position 11 (end of query)",
            expected_kind: Some(ErrorKind::Compilation),
        },
        FailureKindTestCase {
            description: "unparsed text read as an integer is number text",
            code: 6,
            message: "Cannot parse string 'x' as Int32: syntax error at begin of string. Note: there are toInt32OrZero and toInt32OrNull functions",
            expected_kind: Some(ErrorKind::NumberText),
        },
        FailureKindTestCase {
            description: "unparsed text read as an unsigned integer is number text",
            code: 6,
            message: "Cannot parse string 'x' as UInt8: syntax error at begin of string.",
            expected_kind: Some(ErrorKind::NumberText),
        },
        FailureKindTestCase {
            description: "unparsed text read as a float is number text",
            code: 6,
            message: "Cannot parse string '1.5x' as Float32: syntax error at position 3 (parsed just '1.5').",
            expected_kind: Some(ErrorKind::NumberText),
        },
        FailureKindTestCase {
            description: "unparsed text read as a decimal, whose type name holds a comma and a space, is number text",
            code: 6,
            message: "Cannot parse string 'x' as Decimal(9, 2): syntax error at begin of string",
            expected_kind: Some(ErrorKind::NumberText),
        },
        FailureKindTestCase {
            description: "unparsed text read as a Date is date text",
            code: 6,
            message: "Cannot parse string '2024-02-30x' as Date: syntax error at position 10 (parsed just '2024-02-30')",
            expected_kind: Some(ErrorKind::DateText),
        },
        FailureKindTestCase {
            description: "unparsed text read as a Date32 is date text",
            code: 6,
            message: "Cannot parse string '2024-01-01x' as Date32: syntax error at position 10 (parsed just '2024-01-01')",
            expected_kind: Some(ErrorKind::DateText),
        },
        FailureKindTestCase {
            description: "unparsed text read as a DateTime is timestamp text",
            code: 6,
            message: "Cannot parse string '2024-01-01 00:00:00x' as DateTime: syntax error at position 19 (parsed just '2024-01-01 00:00:00')",
            expected_kind: Some(ErrorKind::TimestampText),
        },
        FailureKindTestCase {
            description: "unparsed text read as a DateTime64 is timestamp text",
            code: 6,
            message: "Cannot parse string '2024-01-01 00:00:00.12x' as DateTime64(3): syntax error at position 22 (parsed just '2024-01-01 00:00:00.12')",
            expected_kind: Some(ErrorKind::TimestampText),
        },
        FailureKindTestCase {
            description: "unparsed text read as a Bool is boolean text",
            code: 6,
            message: "Cannot parse string 'x' as Bool: syntax error at begin of string",
            expected_kind: Some(ErrorKind::BooleanText),
        },
        FailureKindTestCase {
            description: "unparsed text read as another type has no kind",
            code: 6,
            message: "Cannot parse string 'x' as UUID: syntax error at begin of string",
            expected_kind: None,
        },
        FailureKindTestCase {
            description: "a code-6 message of another shape has no kind",
            code: 6,
            message: "Cannot parse input: expected '(' before: 'x'",
            expected_kind: None,
        },
        FailureKindTestCase {
            description: "an unknown code has no kind",
            code: 467,
            message: "Cannot parse boolean value here: 'x', should be 'true' or 'false'",
            expected_kind: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            failure_kind(test_case.code, test_case.message),
            Some(test_case.expected_kind),
            "{}",
            test_case.description
        );
    }
}
