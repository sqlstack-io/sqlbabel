use crate::failures::constants::{
    DIVISION_BY_ZERO, JSON_NOT_PARSED, NUMBER_OUT_OF_RANGE, NUMBER_TEXT_OUT_OF_RANGE,
    STRING_TOO_LONG,
};
use crate::failures::main::engine_failure::engine_failure;
use crate::failures::main::tagged_message::tagged_message;
use crate::failures::models::{DuckdbFailure, ErrorKind, SnowflakeCode};
use crate::failures::tests::helpers::untagged;
use crate::failures::tests::test_types::{DuckdbMessageTestCase, SnowflakeErrnoTestCase};

#[test]
fn given_duckdb_message_when_classifying_then_tag_or_fragment_gives_kind() {
    let test_cases = [
        DuckdbMessageTestCase {
            description: "a tagged message names its Snowflake error",
            message: format!(
                "Invalid Input Error: {}",
                tagged_message(DIVISION_BY_ZERO, "Division by zero: at row 1")
            ),
            expected_failure: Some(DuckdbFailure {
                kind: ErrorKind::DivisionByZero,
                snowflake: Some(DIVISION_BY_ZERO),
            }),
        },
        DuckdbMessageTestCase {
            description: "a tagged message with a raise ID names the same Snowflake error",
            message: "Conversion Error: Could not convert string \
                      'sqlbabel:100051#0123456789ab: Division by zero' to INT32"
                .to_owned(),
            expected_failure: Some(DuckdbFailure {
                kind: ErrorKind::DivisionByZero,
                snowflake: Some(DIVISION_BY_ZERO),
            }),
        },
        DuckdbMessageTestCase {
            description: "a tag with an unknown number has no kind",
            message: "Invalid Input Error: sqlbabel:1: unknown".to_owned(),
            expected_failure: None,
        },
        DuckdbMessageTestCase {
            description: "a repeated key is a constraint violation",
            message: "Constraint Error: Duplicate key \"a: 1\" violates primary key constraint.".to_owned(),
            expected_failure: untagged(ErrorKind::ConstraintViolation),
        },
        DuckdbMessageTestCase {
            description: "a row a CHECK refuses is a constraint violation",
            message: "Constraint Error: CHECK constraint failed on table \"t\" with expression CHECK((k > 0))".to_owned(),
            expected_failure: untagged(ErrorKind::ConstraintViolation),
        },
        DuckdbMessageTestCase {
            description: "a constraint message quoting another kind's fragment is still a constraint violation",
            message: "Constraint Error: Duplicate key \"a: Overflow\" violates primary key constraint.".to_owned(),
            expected_failure: untagged(ErrorKind::ConstraintViolation),
        },
        DuckdbMessageTestCase {
            description: "another kind's message quoting the constraint words keeps its own kind",
            message: "Invalid Input Error: Malformed JSON at byte 0 of input: unexpected character.  Input: \"Constraint Error: x\"".to_owned(),
            expected_failure: untagged(ErrorKind::JsonParse),
        },
        DuckdbMessageTestCase {
            description: "an error the query raises on purpose is user raised, whatever its message quotes",
            message: "Invalid Input Error: raised by the query: Overflow sqlbabel:100046".to_owned(),
            expected_failure: untagged(ErrorKind::UserRaised),
        },
        DuckdbMessageTestCase {
            description: "another error quoting the user-raised words keeps its own kind",
            message: "Binder Error: column \"raised by the query: x\" not found".to_owned(),
            expected_failure: untagged(ErrorKind::Compilation),
        },
        DuckdbMessageTestCase {
            description: "text that is not a number",
            message: "Conversion Error: Could not convert string 'x' to INT32".to_owned(),
            expected_failure: untagged(ErrorKind::NumberText),
        },
        DuckdbMessageTestCase {
            description: "text that is not a date",
            message: "Conversion Error: Could not convert string 'x' to DATE".to_owned(),
            expected_failure: untagged(ErrorKind::DateText),
        },
        DuckdbMessageTestCase {
            description: "unbin of a character that is no binary digit",
            message: "Invalid Input Error: Invalid input for binary digit: 2".to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "to_base of a radix it does not take",
            message: "Invalid Input Error: 'to_base' radix must be between 2 and 36".to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "hamming of texts of different lengths",
            message: "Invalid Input Error: Mismatch Function: Strings must be of equal length!"
                .to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "jaccard of a text too short for its n-grams",
            message: "Invalid Input Error: Jaccard Function: An argument too short!".to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "json_group_object of a NULL key",
            message: "Invalid Input Error: json_group_object key cannot be NULL".to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "a required field missing from a strict JSON transform",
            message: r#"Invalid Input Error: Object {} does not have key "a""#.to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "a vector function given a NULL element",
            message: "Invalid Input Error: \"<->\": left argument can not contain NULL values".to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "a vector function given lists of two lengths",
            message: "Invalid Input Error: list_inner_product: list dimensions must be equal, got left length '1' and right length '2'".to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "a list cast to an array of another size",
            message: "Conversion Error: Cannot cast list with length 2 to array with length 3".to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "time_bucket of a width that is not positive",
            message: "Not implemented Error: Period must be greater than 0".to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "time_bucket of a TIMESTAMPTZ width mixing days with time",
            message: "Not implemented Error: Day intervals cannot have time component".to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "time_bucket of a width mixing months with days",
            message: "Not implemented Error: Month intervals cannot have day or time component".to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "unhex of a character that is no hex digit",
            message: "Invalid Input Error: Invalid input for hex digit: z".to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "chr of a number that is no code point",
            message: "Invalid Input Error: Invalid UTF8 Codepoint -1".to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "from_base64 of text that is no base64, even text naming a range",
            message: "Conversion Error: Could not decode string \"out of range\" as base64: length must be a multiple of 4".to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "strptime of text that fits no format, even text naming an overflow",
            message: "Invalid Input Error: Could not parse string \"Overflow\" according to format specifier \"%Y-%m-%d\"".to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "a timestamp past the range of a finer unit",
            message: "Conversion Error: Could not convert Timestamp(MS) to Timestamp(US)".to_owned(),
            expected_failure: untagged(ErrorKind::NumericOverflow),
        },
        DuckdbMessageTestCase {
            description: "a decimal overflow",
            message: "Out of Range Error: Overflow in multiplication of DECIMAL(38)".to_owned(),
            expected_failure: untagged(ErrorKind::NumericOverflow),
        },
        DuckdbMessageTestCase {
            description: "a raise for a rejected argument, even one naming a range",
            message: "Invalid Input Error: argument rejected: the index is out of range".to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "a raise for an unsupported statement, even one naming an argument rejected",
            message: "Invalid Input Error: statement unsupported: CLEAR CACHE, argument rejected"
                .to_owned(),
            expected_failure: untagged(ErrorKind::Unsupported),
        },
        DuckdbMessageTestCase {
            description: "a raise for an object created under a name one has, even one naming a statement unsupported",
            message: "Invalid Input Error: object exists: the function `statement unsupported`"
                .to_owned(),
            expected_failure: untagged(ErrorKind::ObjectExists),
        },
        DuckdbMessageTestCase {
            description: "a raise for a missing object",
            message: "Invalid Input Error: object missing: the function `f2`".to_owned(),
            expected_failure: untagged(ErrorKind::ObjectNotFound),
        },
        DuckdbMessageTestCase {
            description: "DuckDB's own conversion error quoting a raise's marker keeps its own kind",
            message: "Conversion Error: Could not convert string 'object missing' to INT32"
                .to_owned(),
            expected_failure: untagged(ErrorKind::NumberText),
        },
        DuckdbMessageTestCase {
            description: "an invalid input quoting a raise's marker after its start is no raise of it",
            message: "Invalid Input Error: Malformed JSON near 'object exists'".to_owned(),
            expected_failure: untagged(ErrorKind::JsonParse),
        },
        DuckdbMessageTestCase {
            description: "a raise for text read as no number",
            message: "Invalid Input Error: text rejected as a number: the text is not a number"
                .to_owned(),
            expected_failure: untagged(ErrorKind::NumberText),
        },
        DuckdbMessageTestCase {
            description: "a raise for rows a constraint the source checks first refuses",
            message: "Invalid Input Error: constraint rejected: constraint failed".to_owned(),
            expected_failure: untagged(ErrorKind::ConstraintViolation),
        },
        DuckdbMessageTestCase {
            description: "a MERGE whose source matches one target row twice rejects an argument",
            message: "Invalid Input Error: MERGE INTO command cannot affect the same target row more than once. A target row matched more than one source row; ensure the source rows are deduplicated or the ON condition is unique.".to_owned(),
            expected_failure: untagged(ErrorKind::InvalidArgument),
        },
        DuckdbMessageTestCase {
            description: "another invalid input keeps the kind its own words give it",
            message: "Invalid Input Error: Malformed JSON at byte 0 of input: unexpected character."
                .to_owned(),
            expected_failure: untagged(ErrorKind::JsonParse),
        },
        DuckdbMessageTestCase {
            description: "an invalid input no fragment names still has no kind",
            message: "Invalid Input Error: Attempting to execute an unsuccessful or closed pending query result".to_owned(),
            expected_failure: None,
        },
        DuckdbMessageTestCase {
            description: "a missing table is an object not found",
            message: "Catalog Error: Table with name u does not exist!\nDid you mean \"t\"?"
                .to_owned(),
            expected_failure: untagged(ErrorKind::ObjectNotFound),
        },
        DuckdbMessageTestCase {
            description: "a table in a missing schema is an object not found",
            message: "Catalog Error: Table with name \"s9.x\" does not exist because schema \"s9\" does not exist.".to_owned(),
            expected_failure: untagged(ErrorKind::ObjectNotFound),
        },
        DuckdbMessageTestCase {
            description: "a schema created again is an object that exists",
            message: "Catalog Error: Schema with name \"s1\" already exists!".to_owned(),
            expected_failure: untagged(ErrorKind::ObjectExists),
        },
        DuckdbMessageTestCase {
            description: "a missing object whose name holds another kind's words is still an object not found",
            message: "Catalog Error: Table with name Overflow does not exist!".to_owned(),
            expected_failure: untagged(ErrorKind::ObjectNotFound),
        },
        DuckdbMessageTestCase {
            description: "a catalog error naming no object has no kind, though its words name another",
            message: "Catalog Error: Cannot drop entry \"out of range\" because there are entries that depend on it.".to_owned(),
            expected_failure: None,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            engine_failure(&test_case.message),
            test_case.expected_failure,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_tagged_snowflake_error_when_classifying_then_reads_back() {
    let test_cases = [
        DuckdbMessageTestCase {
            description: "DIVISION_BY_ZERO",
            message: tagged_message(DIVISION_BY_ZERO, "a message"),
            expected_failure: Some(DuckdbFailure {
                kind: ErrorKind::DivisionByZero,
                snowflake: Some(DIVISION_BY_ZERO),
            }),
        },
        DuckdbMessageTestCase {
            description: "NUMBER_OUT_OF_RANGE",
            message: tagged_message(NUMBER_OUT_OF_RANGE, "a message"),
            expected_failure: Some(DuckdbFailure {
                kind: ErrorKind::NumericOverflow,
                snowflake: Some(NUMBER_OUT_OF_RANGE),
            }),
        },
        DuckdbMessageTestCase {
            description: "NUMBER_TEXT_OUT_OF_RANGE",
            message: tagged_message(NUMBER_TEXT_OUT_OF_RANGE, "a message"),
            expected_failure: Some(DuckdbFailure {
                kind: ErrorKind::NumericOverflow,
                snowflake: Some(NUMBER_TEXT_OUT_OF_RANGE),
            }),
        },
        DuckdbMessageTestCase {
            description: "JSON_NOT_PARSED",
            message: tagged_message(JSON_NOT_PARSED, "a message"),
            expected_failure: Some(DuckdbFailure {
                kind: ErrorKind::JsonParse,
                snowflake: Some(JSON_NOT_PARSED),
            }),
        },
        DuckdbMessageTestCase {
            description: "STRING_TOO_LONG",
            message: tagged_message(STRING_TOO_LONG, "a message"),
            expected_failure: Some(DuckdbFailure {
                kind: ErrorKind::StringTooLong,
                snowflake: Some(STRING_TOO_LONG),
            }),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            engine_failure(&test_case.message),
            test_case.expected_failure,
            "{}: {}",
            test_case.description,
            test_case.message
        );
    }
}

#[test]
fn given_snowflake_errno_when_classifying_then_errno_and_sqlstate_give_kind() {
    let test_cases = [
        SnowflakeErrnoTestCase {
            description: "numeric overflow",
            errno: NUMBER_OUT_OF_RANGE.errno,
            sqlstate: NUMBER_OUT_OF_RANGE.sqlstate,
            expected_kind: Some(ErrorKind::NumericOverflow),
        },
        SnowflakeErrnoTestCase {
            description: "a known number with another SQLSTATE",
            errno: NUMBER_OUT_OF_RANGE.errno,
            sqlstate: "22000",
            expected_kind: None,
        },
        SnowflakeErrnoTestCase {
            description: "an unknown error",
            errno: 1,
            sqlstate: "00000",
            expected_kind: None,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            SnowflakeCode::kind(test_case.errno, test_case.sqlstate),
            test_case.expected_kind,
            "{}",
            test_case.description
        );
    }
}
