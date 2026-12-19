//! The kinds of recorded Databricks errors, read from their error class.

use sqlbabel_diagnostics::failures::models::{ErrorKind, FailureMode};
use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::databricks::profile::main::databricks_evidence::databricks_evidence;
use crate::databricks::profile::tests::test_types::{
    FailureKindTestCase, ObjectErrorTestCase, ParserErrorTestCase, UserRaisedTestCase,
};
use crate::dialects::types::EvidenceProfile;
use crate::results::models::RecordedFailure;
use crate::verify::_helpers::error_check::error_check;
use crate::verify::models::ErrorCheck;
use crate::verify::types::FailureModes;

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
            description: "the JSON reader's unclassed message for a bad first token is a JSON parse error",
            message: Some(
                "Unrecognized token 'Spark': was expecting (JSON String, Number, Array, Object or token 'null', 'true' or 'false')",
            ),
            expected_kind: Some(ErrorKind::JsonParse),
        },
        FailureKindTestCase {
            description: "the JSON reader's unclassed message for a bad first byte is a JSON parse error",
            message: Some("Invalid UTF-8 start byte 0xa9"),
            expected_kind: Some(ErrorKind::JsonParse),
        },
        FailureKindTestCase {
            description: "an unclassed message that opens like no known reader error has no kind",
            message: Some("Invalid XPath 'a['"),
            expected_kind: None,
        },
        FailureKindTestCase {
            description: "a datetime pattern holding a letter Spark rejects is an invalid argument",
            message: Some(
                "[INVALID_DATETIME_PATTERN.ILLEGAL_CHARACTER] Unrecognized datetime pattern: Spark SQL. Illegal pattern character found in datetime pattern: p. Please provide legal character. SQLSTATE: 22007",
            ),
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "a remainder by zero is a division by zero",
            message: Some("[REMAINDER_BY_ZERO] Remainder by zero. SQLSTATE: 22012"),
            expected_kind: Some(ErrorKind::DivisionByZero),
        },
        FailureKindTestCase {
            description: "a Unity Catalog message names its class after its request's id",
            message: Some(
                "[RequestId=<id> ErrorClass=INVALID_PARAMETER_VALUE.SCHEMA_NOT_EMPTY] Schema '<home_catalog>.s1' is not empty. The schema has 1 tables(s), 0 functions(s), 0 volumes(s)",
            ),
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "a statement a SQL warehouse does not run is unsupported",
            message: Some(
                "[NOT_SUPPORTED_WITH_DB_SQL] CLEAR CACHE is not supported on a SQL warehouse. SQLSTATE: 0A000",
            ),
            expected_kind: Some(ErrorKind::Unsupported),
        },
        FailureKindTestCase {
            description: "a transaction writing a table outside the catalog is unsupported, read by its class",
            message: Some(
                "[TRANSACTION_NOT_SUPPORTED.WRITE_NON_CATALOG_MANAGED_TABLE] Failed to execute the statement. SQLSTATE: 0A000",
            ),
            expected_kind: Some(ErrorKind::Unsupported),
        },
        FailureKindTestCase {
            description: "a command Unity Catalog does not run is unsupported, read by its class",
            message: Some(
                "[UC_COMMAND_NOT_SUPPORTED.WITHOUT_RECOMMENDATION] The command(s): ALTER TABLE (rename partition) are not supported in Unity Catalog.  SQLSTATE: 0AKUC",
            ),
            expected_kind: Some(ErrorKind::Unsupported),
        },
        FailureKindTestCase {
            description: "a lasting view over a temporary table is unsupported",
            message: Some(
                "[INVALID_TEMP_OBJ_REFERENCE] Cannot create the persistent object `<home_catalog>`.`<case_schema>`.`v` of the type VIEW because it references to the temporary object `u` of the type TABLE. SQLSTATE: 42K0F",
            ),
            expected_kind: Some(ErrorKind::Unsupported),
        },
        FailureKindTestCase {
            description: "dropping a bloom filter index a column lacks is an object not found, not unsupported",
            message: Some(
                "[DELTA_CANNOT_DROP_BLOOM_FILTER_ON_NON_INDEXED_COLUMN] Cannot drop bloom filter index on a non indexed column: a. SQLSTATE: 42703",
            ),
            expected_kind: Some(ErrorKind::ObjectNotFound),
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
            description: "REPEAT's integer overflow, a whole message without a class, is a numeric overflow",
            message: Some("integer overflow"),
            expected_kind: Some(ErrorKind::NumericOverflow),
        },
        FailureKindTestCase {
            description: "MAP_FROM_ARRAYS of arrays of other lengths, a whole message without a class, is an invalid argument",
            message: Some("The key array and value array of MapData must have the same length."),
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "a message without a class that only opens like a known one has no kind",
            message: Some("integer overflow in the account's quota"),
            expected_kind: None,
        },
        FailureKindTestCase {
            description: "a schema created again is an object that exists",
            message: Some(
                "[SCHEMA_ALREADY_EXISTS] Cannot create schema `s1` because it already exists. SQLSTATE: 42P06",
            ),
            expected_kind: Some(ErrorKind::ObjectExists),
        },
        FailureKindTestCase {
            description: "a missing table or view is an object not found",
            message: Some(
                "[TABLE_OR_VIEW_NOT_FOUND] The table or view `u` cannot be found. SQLSTATE: 42P01",
            ),
            expected_kind: Some(ErrorKind::ObjectNotFound),
        },
        FailureKindTestCase {
            description: "a routine the search path does not hold is an object not found",
            message: Some(
                "[UNRESOLVED_ROUTINE] Cannot resolve routine `f1` on search path [`system`.`builtin`, `system`.`ai`]. SQLSTATE: 42883; line 1 pos 23",
            ),
            expected_kind: Some(ErrorKind::ObjectNotFound),
        },
        FailureKindTestCase {
            description: "a missing catalog, as the warehouse names it, is an object not found",
            message: Some(
                "[NO_SUCH_CATALOG_EXCEPTION] Catalog 'c9' was not found. Please verify the catalog name and then retry the query or command again. SQLSTATE: 42704",
            ),
            expected_kind: Some(ErrorKind::ObjectNotFound),
        },
        FailureKindTestCase {
            description: "a missing struct field is no catalog object",
            message: Some(
                "[FIELD_NOT_FOUND] No such struct field `c` in `a`, `b`. SQLSTATE: 42704",
            ),
            expected_kind: None,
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
            environment: None,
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

#[test]
fn given_a_merge_cardinality_error_when_read_then_only_the_exact_condition_matches() {
    let test_cases = [
        FailureKindTestCase {
            description: "multiple source rows attempt to change the same target row",
            message: Some(
                "[DELTA_MULTIPLE_SOURCE_ROW_MATCHING_TARGET_ROW_IN_MERGE] Cannot perform Merge",
            ),
            expected_kind: Some(ErrorKind::InvalidArgument),
        },
        FailureKindTestCase {
            description: "another condition with the same SQLSTATE is unknown",
            message: Some("[OTHER_MERGE_CONDITION] Cannot perform Merge"),
            expected_kind: None,
        },
        FailureKindTestCase {
            description: "a subclass does not inherit this mapping",
            message: Some(
                "[DELTA_MULTIPLE_SOURCE_ROW_MATCHING_TARGET_ROW_IN_MERGE.OTHER] Cannot perform Merge",
            ),
            expected_kind: None,
        },
    ];
    for test_case in test_cases {
        let failure = RecordedFailure {
            environment: None,
            errno: None,
            sqlstate: Some("21506".to_owned()),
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

#[test]
fn given_a_parser_disagreement_when_compared_then_only_the_declared_specific_raise_agrees() {
    let policy = load_policy(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../sqlbabel-policy/policy-databricks.toml"),
    )
    .expect("the Databricks policy loads");
    let rule = "rule.databricks.date_function";
    let modes: FailureModes = [(
        rule.to_owned(),
        vec![FailureMode {
            kind: ErrorKind::TimeParserDisagreement,
            snowflake: &[],
        }],
    )]
    .into();
    let provenance = Provenance {
        rules: [rule.to_owned()].into(),
        ..Provenance::default()
    };
    let message =
        "[INCONSISTENT_BEHAVIOR_CROSS_VERSION.PARSE_DATETIME_BY_NEW_PARSER] Fail to parse";
    let raised = "Invalid Input Error: the corrected time parser rejected a legacy date";
    let test_cases = [
        ParserErrorTestCase {
            description: "exact parser disagreement",
            recorded: message,
            state: "42K0B",
            error: raised,
            expected_agrees: true,
        },
        ParserErrorTestCase {
            description: "wrong state",
            recorded: message,
            state: "22007",
            error: raised,
            expected_agrees: false,
        },
        ParserErrorTestCase {
            description: "different subclass",
            recorded: "[INCONSISTENT_BEHAVIOR_CROSS_VERSION.READ_ANCIENT_DATETIME]",
            state: "42K0B",
            error: raised,
            expected_agrees: false,
        },
        ParserErrorTestCase {
            description: "ordinary parse failure",
            recorded: "[CANNOT_PARSE_TIMESTAMP]",
            state: "22007",
            error: raised,
            expected_agrees: false,
        },
        ParserErrorTestCase {
            description: "timestamp format error",
            recorded: message,
            state: "42K0B",
            error: "Invalid Input Error: invalid timestamp field format",
            expected_agrees: false,
        },
        ParserErrorTestCase {
            description: "unsupported timestamp",
            recorded: message,
            state: "42K0B",
            error: "Invalid Input Error: no rule reads this text as Databricks reads a timestamp",
            expected_agrees: false,
        },
        ParserErrorTestCase {
            description: "extra text",
            recorded: message,
            state: "42K0B",
            error: "Invalid Input Error: the corrected time parser rejected a legacy date: extra",
            expected_agrees: false,
        },
    ];
    for test_case in test_cases {
        let recorded = RecordedFailure {
            environment: None,
            errno: None,
            sqlstate: Some(test_case.state.to_owned()),
            message: Some(test_case.recorded.to_owned()),
        };
        let result = error_check((&recorded, test_case.error), &provenance, (&policy, &modes));
        assert_eq!(
            matches!(result, ErrorCheck::Agrees { .. }),
            test_case.expected_agrees,
            "{}: {result:?}",
            test_case.description
        );
        assert!(
            !test_case.expected_agrees
                || matches!(
                    error_check(
                        (&recorded, test_case.error),
                        &Provenance::default(),
                        (&policy, &modes)
                    ),
                    ErrorCheck::Undeclared { .. }
                ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_recorded_user_raised_error_when_duckdb_fails_then_only_its_own_raise_agrees() {
    let policy = load_policy(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../sqlbabel-policy/policy-databricks.toml"),
    )
    .expect("the Databricks policy loads");
    let raise_rule = "rule.databricks.raise";
    let failure_modes: FailureModes = [(
        raise_rule.to_owned(),
        vec![FailureMode {
            kind: ErrorKind::UserRaised,
            snowflake: &[],
        }],
    )]
    .into();
    let provenance = Provenance {
        rules: [raise_rule.to_owned()].into(),
        ..Provenance::default()
    };
    let recorded = RecordedFailure {
        environment: None,
        errno: None,
        sqlstate: Some("P0001".to_owned()),
        message: Some("[USER_RAISED_EXCEPTION] boom SQLSTATE: P0001".to_owned()),
    };
    let test_cases = [
        UserRaisedTestCase {
            description: "the converted query's own raise of the message agrees",
            error: "Invalid Input Error: raised by the query: boom",
            expected_agrees: true,
        },
        UserRaisedTestCase {
            description: "a bind error of the converted query is no match",
            error: "Binder Error: Referenced column \"x1\" not found in FROM clause!",
            expected_agrees: false,
        },
        UserRaisedTestCase {
            description: "a parse error of the converted query is no match",
            error: "Parser Error: syntax error at or near \"raise_error\"",
            expected_agrees: false,
        },
        UserRaisedTestCase {
            description: "a function DuckDB lacks is no match",
            error: "Catalog Error: Scalar Function with name raise_error does not exist!",
            expected_agrees: false,
        },
        UserRaisedTestCase {
            description: "another argument rejection is no match, though it is an invalid argument",
            error: "Invalid Input Error: argument rejected: the step does not reach the stop of the sequence",
            expected_agrees: false,
        },
    ];
    for test_case in test_cases {
        let check = error_check(
            (&recorded, test_case.error),
            &provenance,
            (&policy, &failure_modes),
        );
        assert_eq!(
            matches!(
                check,
                ErrorCheck::Agrees {
                    kind: ErrorKind::UserRaised
                }
            ),
            test_case.expected_agrees,
            "{}: {check:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_recorded_object_error_when_duckdb_fails_then_only_the_same_object_kind_agrees() {
    let policy = load_policy(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../sqlbabel-policy/policy-databricks.toml"),
    )
    .expect("the Databricks policy loads");
    let rule = "rule.databricks.object";
    let failure_modes: FailureModes = [(
        rule.to_owned(),
        [
            ErrorKind::ObjectExists,
            ErrorKind::ObjectNotFound,
            ErrorKind::DivisionByZero,
        ]
        .map(|kind| FailureMode {
            kind,
            snowflake: &[],
        })
        .to_vec(),
    )]
    .into();
    let provenance = Provenance {
        rules: [rule.to_owned()].into(),
        ..Provenance::default()
    };
    let exists = "[SCHEMA_ALREADY_EXISTS] Cannot create schema `s1` because it already exists. SQLSTATE: 42P06";
    let missing =
        "[TABLE_OR_VIEW_NOT_FOUND] The table or view `u` cannot be found. SQLSTATE: 42P01";
    let test_cases = [
        ObjectErrorTestCase {
            description: "a schema DuckDB also finds existing agrees",
            recorded: exists,
            error: "Catalog Error: Schema with name \"s1\" already exists!",
            expected_agrees: true,
        },
        ObjectErrorTestCase {
            description: "a table DuckDB also finds missing agrees",
            recorded: missing,
            error: "Catalog Error: Table with name u does not exist!",
            expected_agrees: true,
        },
        ObjectErrorTestCase {
            description: "an existing object is no match for a missing one",
            recorded: exists,
            error: "Catalog Error: Schema with name s1 does not exist!",
            expected_agrees: false,
        },
        ObjectErrorTestCase {
            description: "a missing object is no match for an existing one",
            recorded: missing,
            error: "Catalog Error: Table with name \"u\" already exists!",
            expected_agrees: false,
        },
        ObjectErrorTestCase {
            description: "a value error is no match for a missing object",
            recorded: missing,
            error: "Invalid Input Error: Division by zero",
            expected_agrees: false,
        },
        ObjectErrorTestCase {
            description: "a missing object is no match for a value error",
            recorded: "[DIVIDE_BY_ZERO] Division by zero. SQLSTATE: 22012",
            error: "Catalog Error: Table with name u does not exist!",
            expected_agrees: false,
        },
        ObjectErrorTestCase {
            description: "a catalog error naming no object stays unknown, so no match",
            recorded: missing,
            error: "Catalog Error: Cannot drop entry \"u\" because there are entries that depend on it.",
            expected_agrees: false,
        },
    ];
    for test_case in test_cases {
        let recorded = RecordedFailure {
            environment: None,
            errno: None,
            sqlstate: None,
            message: Some(test_case.recorded.to_owned()),
        };
        let check = error_check(
            (&recorded, test_case.error),
            &provenance,
            (&policy, &failure_modes),
        );
        assert_eq!(
            matches!(check, ErrorCheck::Agrees { .. }),
            test_case.expected_agrees,
            "{}: {check:?}",
            test_case.description
        );
    }
}
