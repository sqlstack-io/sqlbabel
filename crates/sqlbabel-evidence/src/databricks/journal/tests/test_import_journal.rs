use serde_json::json;
use sqlbabel_compare::values::models::CanonicalValue;

use crate::databricks::journal::tests::helpers::{
    decoded_cell, decoded_cell_from, outcome_of, read_with_microseconds, refusal_of,
    stored_message, written_format,
};
use crate::databricks::journal::tests::test_types::{
    CellTestCase, FormatCellTestCase, LinkTestCase, MicrosecondRead, MicrosecondReadTestCase,
    Outcome, OutcomeTestCase, Refusal, StoredMessageTestCase, WrittenFormatTestCase,
};

#[test]
fn given_a_recorded_cell_when_importing_then_it_reads_back_as_its_declared_type() {
    let number = |unscaled, scale| Some(CanonicalValue::Number { unscaled, scale });
    let test_cases = [
        CellTestCase {
            description: "an INT is a whole number",
            type_text: "INT",
            cell: Some("-7"),
            expected_value: number(-7, 0),
        },
        CellTestCase {
            description: "an INT outside 32 bits is refused",
            type_text: "INT",
            cell: Some("2147483648"),
            expected_value: None,
        },
        CellTestCase {
            description: "a NULL cell is NULL",
            type_text: "INT",
            cell: None,
            expected_value: Some(CanonicalValue::Null),
        },
        CellTestCase {
            description: "a DECIMAL keeps its digits",
            type_text: "DECIMAL(10,2)",
            cell: Some("2.50"),
            expected_value: number(25, 1),
        },
        CellTestCase {
            description: "the statement API writes small decimals with a negative exponent",
            type_text: "DECIMAL(10,9)",
            cell: Some("1E-9"),
            expected_value: number(1, 9),
        },
        CellTestCase {
            description: "fractional places include both coefficient and exponent",
            type_text: "DECIMAL(10,9)",
            cell: Some("-1.2E-9"),
            expected_value: None,
        },
        CellTestCase {
            description: "a DECIMAL with more fraction digits than its scale is refused",
            type_text: "DECIMAL(10,2)",
            cell: Some("2.505"),
            expected_value: None,
        },
        CellTestCase {
            description: "a DOUBLE reads Infinity as Databricks writes it",
            type_text: "DOUBLE",
            cell: Some("Infinity"),
            expected_value: Some(CanonicalValue::Float64(f64::INFINITY.to_bits())),
        },
        CellTestCase {
            description: "a TIMESTAMP past year 9999 is read from its signed year",
            type_text: "TIMESTAMP",
            cell: Some("+10000-03-01T00:00:01.5Z"),
            expected_value: Some(CanonicalValue::Timestamp {
                nanos: 253_407_484_801_500_000_000_i128,
                zone: Some("UTC".to_owned()),
            }),
        },
        CellTestCase {
            description: "a TIMESTAMP before year 1 is read from its minus sign and four digits",
            type_text: "TIMESTAMP",
            cell: Some("-0001-12-31T00:00:00Z"),
            expected_value: Some(CanonicalValue::Timestamp {
                nanos: -62_167_305_600_000_000_000_i128,
                zone: Some("UTC".to_owned()),
            }),
        },
        CellTestCase {
            description: "the leap day of year 10000, divisible by 400, is read",
            type_text: "TIMESTAMP",
            cell: Some("+10000-02-29T00:00:00Z"),
            expected_value: Some(CanonicalValue::Timestamp {
                nanos: 253_407_398_400_000_000_000_i128,
                zone: Some("UTC".to_owned()),
            }),
        },
        CellTestCase {
            description: "a plus sign before a four-digit year, which Databricks never writes, is refused",
            type_text: "TIMESTAMP",
            cell: Some("+2024-01-01T00:00:00Z"),
            expected_value: None,
        },
        CellTestCase {
            description: "a day its month lacks is refused rather than carried into the next month",
            type_text: "TIMESTAMP",
            cell: Some("+10000-02-30T00:00:00Z"),
            expected_value: None,
        },
        CellTestCase {
            description: "a signed field of the time of day is refused",
            type_text: "TIMESTAMP",
            cell: Some("+10000-01-01T-1:00:00Z"),
            expected_value: None,
        },
        CellTestCase {
            description: "a FILE is compared as the text Databricks writes",
            type_text: "FILE",
            cell: None,
            expected_value: Some(CanonicalValue::Null),
        },
        CellTestCase {
            description: "a TIMESTAMP is a UTC instant to the millisecond",
            type_text: "TIMESTAMP",
            cell: Some("2016-07-30T12:34:56.789Z"),
            expected_value: Some(CanonicalValue::Timestamp {
                nanos: 1_469_882_096_789_000_000,
                zone: Some("UTC".to_owned()),
            }),
        },
        CellTestCase {
            description: "a TIMESTAMP written without its UTC mark is refused",
            type_text: "TIMESTAMP",
            cell: Some("2016-07-30T12:34:56.000"),
            expected_value: None,
        },
        CellTestCase {
            description: "a TIMESTAMP_NTZ is a wall-clock time without a zone",
            type_text: "TIMESTAMP_NTZ",
            cell: Some("1999-12-31T23:59:59.999"),
            expected_value: Some(CanonicalValue::Timestamp {
                nanos: 946_684_799_999_000_000,
                zone: None,
            }),
        },
        CellTestCase {
            description: "a DATE counts days from 1970, leap days included",
            type_text: "DATE",
            cell: Some("2024-02-29"),
            expected_value: Some(CanonicalValue::Date(19_782)),
        },
        CellTestCase {
            description: "a TIME(6) keeps microseconds",
            type_text: "TIME(6)",
            cell: Some("00:35:47.483647"),
            expected_value: Some(CanonicalValue::Time(2_147_483_647_000)),
        },
        CellTestCase {
            description: "a BINARY is base64",
            type_text: "BINARY",
            cell: Some("U3Bhcms="),
            expected_value: Some(CanonicalValue::Binary(b"Spark".to_vec())),
        },
        CellTestCase {
            description: "a BOOLEAN is only true or false",
            type_text: "BOOLEAN",
            cell: Some("yes"),
            expected_value: None,
        },
        CellTestCase {
            description: "an ARRAY compares as Databricks's text",
            type_text: "ARRAY<INT>",
            cell: Some("[1,null]"),
            expected_value: Some(CanonicalValue::Text("[1,null]".to_owned())),
        },
        CellTestCase {
            description: "a FILE compares as Databricks's text",
            type_text: "FILE",
            cell: Some("x"),
            expected_value: Some(CanonicalValue::Text("x".to_owned())),
        },
        CellTestCase {
            description: "a type the reader does not know is refused",
            type_text: "NO_SUCH_TYPE",
            cell: Some("x"),
            expected_value: None,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            decoded_cell(test_case.type_text, test_case.cell),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_journal_line_when_importing_then_only_case_outcomes_are_recorded_once() {
    let failed = |message: &str| json!({"state": "FAILED", "error": {"error_code": "BAD_REQUEST", "message": message}});
    let pending = |reason: &str| Outcome {
        sqlstate: None,
        pending_reason: Some(reason.to_owned()),
        already_recorded: 0,
        environment: false,
    };
    let environment = |sqlstate: Option<&str>| Outcome {
        sqlstate: sqlstate.map(str::to_owned),
        pending_reason: None,
        already_recorded: 1,
        environment: true,
    };
    let test_cases = [
        OutcomeTestCase {
            description: "rows are recorded, and a second import leaves them",
            fields: json!({
                "state": "SUCCEEDED",
                "columns": [{"name": "r", "type_name": "INT", "type_text": "INT"}],
                "rows": [["1"]],
                "row_count": 1,
                "truncated": false,
            }),
            expected_outcome: Outcome {
                sqlstate: None,
                pending_reason: None,
                already_recorded: 1,
                environment: false,
            },
        },
        OutcomeTestCase {
            description: "a data exception is the case's outcome",
            fields: failed("[ARITHMETIC_OVERFLOW] overflow. SQLSTATE: 22003"),
            expected_outcome: Outcome {
                sqlstate: Some("22003".to_owned()),
                pending_reason: None,
                already_recorded: 1,
                environment: false,
            },
        },
        OutcomeTestCase {
            description: "a Delta CHECK violation names the rejected row",
            fields: failed(
                "[DELTA_VIOLATE_CONSTRAINT_WITH_VALUES] CHECK constraint positive violated. SQLSTATE: 23001",
            ),
            expected_outcome: Outcome {
                sqlstate: Some("23001".to_owned()),
                pending_reason: None,
                already_recorded: 1,
                environment: false,
            },
        },
        OutcomeTestCase {
            description: "the Delta check class cannot override a different SQLSTATE",
            fields: failed("[DELTA_VIOLATE_CONSTRAINT_WITH_VALUES] failed. SQLSTATE: 22003"),
            expected_outcome: pending("SQLSTATE 22003"),
        },
        OutcomeTestCase {
            description: "a different condition with the same integrity state remains pending",
            fields: failed("[DELTA_VIOLATE_CONSTRAINT_WITH_VALUES.OTHER] failed. SQLSTATE: 23001"),
            expected_outcome: pending("SQLSTATE 23001"),
        },
        OutcomeTestCase {
            description: "a permission error depends on the account, not the case",
            fields: failed("[INSUFFICIENT_PERMISSIONS] denied. SQLSTATE: 42501"),
            expected_outcome: pending("SQLSTATE 42501"),
        },
        OutcomeTestCase {
            description: "an array longer than the JVM allocates, a whole message without a class, is the case's outcome",
            fields: failed("Requested array size exceeds VM limit"),
            expected_outcome: Outcome {
                sqlstate: None,
                pending_reason: None,
                already_recorded: 1,
                environment: false,
            },
        },
        OutcomeTestCase {
            description: "an error naming no SQLSTATE that the account's file access raises is recorded as the environment's answer",
            fields: failed("Unauthorized path for a file reference."),
            expected_outcome: environment(None),
        },
        OutcomeTestCase {
            description: "an engine fault is recorded as the environment's answer, not the case's",
            fields: failed(
                "[INTERNAL_ERROR] The Spark SQL phase optimization failed with an internal error. SQLSTATE: XX000",
            ),
            expected_outcome: environment(Some("XX000")),
        },
        OutcomeTestCase {
            description: "an error without a message is recorded as the environment's answer",
            fields: failed(""),
            expected_outcome: environment(None),
        },
        OutcomeTestCase {
            description: "a negative ST_SIMPLIFY tolerance, a whole message without a class, is the case's outcome",
            fields: failed("Tolerance must be non-negative"),
            expected_outcome: Outcome {
                sqlstate: None,
                pending_reason: None,
                already_recorded: 1,
                environment: false,
            },
        },
        OutcomeTestCase {
            description: "an error naming no SQLSTATE that the case raises is its outcome",
            fields: failed("The key array and value array of MapData must have the same length."),
            expected_outcome: Outcome {
                sqlstate: None,
                pending_reason: None,
                already_recorded: 1,
                environment: false,
            },
        },
        OutcomeTestCase {
            description: "an error naming no SQLSTATE that opens as one the case raises is its outcome",
            fields: failed(
                "Invalid XPath 'Spark SQL'javax.xml.transform.TransformerException: Extra illegal tokens: 'SQL'",
            ),
            expected_outcome: Outcome {
                sqlstate: None,
                pending_reason: None,
                already_recorded: 1,
                environment: false,
            },
        },
        OutcomeTestCase {
            description: "a partition location a Delta table refuses, a whole message without a class, is the case's outcome",
            fields: failed("ALTER TABLE SET LOCATION does not support partition for v2 tables."),
            expected_outcome: Outcome {
                sqlstate: None,
                pending_reason: None,
                already_recorded: 1,
                environment: false,
            },
        },
        OutcomeTestCase {
            description: "a connector GET of a file the volume does not hold is the case's outcome",
            fields: failed(
                "Staging operation over HTTP was unsuccessful: 404-{\"error_code\" : \"NOT_FOUND\"}",
            ),
            expected_outcome: Outcome {
                sqlstate: None,
                pending_reason: None,
                already_recorded: 1,
                environment: false,
            },
        },
        OutcomeTestCase {
            description: "a staging failure other than a missing file depends on the environment",
            fields: failed("Staging operation over HTTP was unsuccessful: 503-unavailable"),
            expected_outcome: pending("SQLSTATE unknown"),
        },
        OutcomeTestCase {
            description: "a recordable message without a SQLSTATE must be the whole message",
            fields: failed("integer overflow in the account's quota"),
            expected_outcome: pending("SQLSTATE unknown"),
        },
        OutcomeTestCase {
            description: "a classed message naming no SQLSTATE takes the one the server returned",
            fields: json!({"state": "FAILED", "error": {"error_code": "DELTA_OPERATION_NOT_ALLOWED_DETAIL", "message": "[DELTA_OPERATION_NOT_ALLOWED_DETAIL] Operation not allowed: `ALTER TABLE ADD PARTITION` is not supported for Delta tables", "sqlstate": "0AKDC"}}),
            expected_outcome: Outcome {
                sqlstate: Some("0AKDC".to_owned()),
                pending_reason: None,
                already_recorded: 1,
                environment: false,
            },
        },
        OutcomeTestCase {
            description: "the SQLSTATE a message names wins over the one the server returned",
            fields: json!({"state": "FAILED", "error": {"error_code": "CAST_INVALID_INPUT", "message": "[CAST_INVALID_INPUT] The value 'q' cannot be cast. SQLSTATE: 22018", "sqlstate": "42000"}}),
            expected_outcome: Outcome {
                sqlstate: Some("22018".to_owned()),
                pending_reason: None,
                already_recorded: 1,
                environment: false,
            },
        },
        OutcomeTestCase {
            description: "a classed message naming no SQLSTATE stays pending when the server returned none",
            fields: json!({"state": "FAILED", "error": {"error_code": "DELTA_OPERATION_NOT_ALLOWED_DETAIL", "message": "[DELTA_OPERATION_NOT_ALLOWED_DETAIL] Operation not allowed: `ALTER TABLE ADD PARTITION` is not supported for Delta tables"}}),
            expected_outcome: pending("SQLSTATE unknown"),
        },
        OutcomeTestCase {
            description: "an error the case raises itself is its outcome, though its SQLSTATE class is not",
            fields: failed("[USER_RAISED_EXCEPTION] x SQLSTATE: P0001"),
            expected_outcome: Outcome {
                sqlstate: Some("P0001".to_owned()),
                pending_reason: None,
                already_recorded: 1,
                environment: false,
            },
        },
        OutcomeTestCase {
            description: "a subclass of a recordable error class is the case's outcome",
            fields: failed("[COLLECTION_SIZE_LIMIT_EXCEEDED.PARAMETER] too many. SQLSTATE: 54000"),
            expected_outcome: Outcome {
                sqlstate: Some("54000".to_owned()),
                pending_reason: None,
                already_recorded: 1,
                environment: false,
            },
        },
        OutcomeTestCase {
            description: "a feature the warehouse has not enabled is recorded as the environment's answer",
            fields: failed("[FEATURE_NOT_ENABLED] off. SQLSTATE: 56038"),
            expected_outcome: environment(Some("56038")),
        },
        OutcomeTestCase {
            description: "another error of a class no case outcome has stays pending",
            fields: failed("[CONNECTION_POOL_EXHAUSTED] busy. SQLSTATE: 08004"),
            expected_outcome: pending("SQLSTATE 08004"),
        },
        OutcomeTestCase {
            description: "a truncated result is not recorded",
            fields: json!({
                "state": "SUCCEEDED",
                "columns": [{"name": "r", "type_name": "INT", "type_text": "INT"}],
                "rows": [["1"]],
                "row_count": 2,
                "truncated": true,
            }),
            expected_outcome: pending("holds 1 of Some(2) rows"),
        },
    ];

    for test_case in test_cases {
        let fragment = test_case.expected_outcome.pending_reason.as_deref();
        assert_eq!(
            outcome_of(&test_case.fields, fragment),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_cells_decoded_from_arrow_when_importing_then_timestamps_keep_their_microseconds() {
    let instant = |nanos, zone: Option<&str>| {
        Some(CanonicalValue::Timestamp {
            nanos,
            zone: zone.map(str::to_owned),
        })
    };
    let test_cases = [
        FormatCellTestCase {
            description: "an Arrow TIMESTAMP before 1970 keeps its microseconds",
            result_format: Some("ARROW_STREAM"),
            type_text: "TIMESTAMP",
            cell: "1969-12-31T23:59:59.999993Z",
            expected_value: instant(-7_000, Some("UTC")),
        },
        FormatCellTestCase {
            description: "an Arrow TIMESTAMP_NTZ keeps its microseconds",
            result_format: Some("ARROW_STREAM"),
            type_text: "TIMESTAMP_NTZ",
            cell: "2016-07-30T12:34:56.789012",
            expected_value: instant(1_469_882_096_789_012_000, None),
        },
        FormatCellTestCase {
            description: "JSON_ARRAY text still reads to the millisecond it holds",
            result_format: None,
            type_text: "TIMESTAMP",
            cell: "1969-12-31T23:59:59.999Z",
            expected_value: instant(-1_000_000, Some("UTC")),
        },
        FormatCellTestCase {
            description: "an Arrow TIMESTAMP written without its UTC mark is refused",
            result_format: Some("ARROW_STREAM"),
            type_text: "TIMESTAMP",
            cell: "2016-07-30T12:34:56.000001",
            expected_value: None,
        },
        FormatCellTestCase {
            description: "cells from a format the reader does not know are refused",
            result_format: Some("CSV"),
            type_text: "INT",
            cell: "1",
            expected_value: None,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            decoded_cell_from(
                test_case.result_format,
                test_case.type_text,
                Some(test_case.cell)
            ),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_journal_line_when_importing_then_only_arrow_rows_name_their_format() {
    let rows = |format: Option<&str>| {
        json!({
            "state": "SUCCEEDED",
            "columns": [{"name": "r", "type_name": "INT", "type_text": "INT"}],
            "rows": [["1"]],
            "row_count": 1,
            "truncated": false,
            "result_format": format,
        })
    };
    let test_cases = [
        WrittenFormatTestCase {
            description: "JSON_ARRAY rows are written as before, without the key",
            fields: rows(None),
            expected_format: None,
        },
        WrittenFormatTestCase {
            description: "Arrow rows name their format",
            fields: rows(Some("ARROW_STREAM")),
            expected_format: Some(json!("ARROW_STREAM")),
        },
        WrittenFormatTestCase {
            description: "an error holds no cells to name a format for",
            fields: json!({
                "state": "FAILED",
                "result_format": "ARROW_STREAM",
                "error": {"message": "[ARITHMETIC_OVERFLOW] overflow. SQLSTATE: 22003"},
            }),
            expected_format: None,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            written_format(&test_case.fields),
            test_case.expected_format,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_journal_line_holding_a_chunk_link_when_importing_then_it_is_refused_unwritten() {
    let link = "https://storage.example.com/chunk0?X-Amz-Signature=0123abcd";
    let arrow = |field: &str, value: serde_json::Value| {
        let mut fields = json!({"state": "SUCCEEDED", "result_format": "ARROW_STREAM"});
        fields[field] = value;
        fields
    };
    let refused = |field: &str| Refusal {
        error: Some(format!("unknown field `{field}`")),
        written: 0,
    };
    let test_cases = [
        LinkTestCase {
            description: "the API's list of chunk links",
            fields: arrow(
                "external_links",
                json!([{"chunk_index": 0, "external_link": link}]),
            ),
            expected_refusal: refused("external_links"),
        },
        LinkTestCase {
            description: "one chunk's presigned link",
            fields: arrow("external_link", json!(link)),
            expected_refusal: refused("external_link"),
        },
        LinkTestCase {
            description: "the link to the next chunk",
            fields: arrow(
                "next_chunk_internal_link",
                json!("/api/2.0/sql/statements/s/result/chunks/1"),
            ),
            expected_refusal: refused("next_chunk_internal_link"),
        },
    ];

    for test_case in test_cases {
        let fragment = test_case.expected_refusal.error.as_deref().unwrap_or("");
        assert_eq!(
            refusal_of(&test_case.fields, fragment),
            test_case.expected_refusal,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_truncated_recording_when_a_microsecond_re_recording_exists_then_verify_judges_it() {
    let instant = |nanos, zone: Option<&str>| {
        Some(CanonicalValue::Timestamp {
            nanos,
            zone: zone.map(str::to_owned),
        })
    };
    let judged = |receipt_named, value| MicrosecondRead {
        receipt_named,
        value,
        refusal: None,
    };
    let test_cases = [
        MicrosecondReadTestCase {
            description: "a truncated recording without a re-recording is judged as stored",
            type_text: "TIMESTAMP",
            stored: &["1969-12-31T23:59:59.999Z"],
            finer: None,
            expected_read: judged(false, instant(-1_000_000, Some("UTC"))),
        },
        MicrosecondReadTestCase {
            description: "a re-recording flooring to the stored rows is judged in their place",
            type_text: "TIMESTAMP",
            stored: &["1969-12-31T23:59:59.999Z"],
            finer: Some(&["1969-12-31T23:59:59.999993Z"]),
            expected_read: judged(true, instant(-7_000, Some("UTC"))),
        },
        MicrosecondReadTestCase {
            description: "a TIMESTAMP_NTZ re-recording keeps its microseconds",
            type_text: "TIMESTAMP_NTZ",
            stored: &["2016-07-30T12:34:56.789"],
            finer: Some(&["2016-07-30T12:34:56.789012"]),
            expected_read: judged(true, instant(1_469_882_096_789_012_000, None)),
        },
        MicrosecondReadTestCase {
            description: "a re-recording differing beyond the millisecond is a finding",
            type_text: "TIMESTAMP",
            stored: &["1969-12-31T23:59:59.999Z"],
            finer: Some(&["1969-12-31T23:59:59.998993Z"]),
            expected_read: MicrosecondRead {
                receipt_named: false,
                value: None,
                refusal: Some("disagrees with the stored rows".to_owned()),
            },
        },
        MicrosecondReadTestCase {
            description: "a column stored in its type's own unit ignores a re-recording",
            type_text: "INT",
            stored: &["7"],
            finer: Some(&["8"]),
            expected_read: judged(
                false,
                Some(CanonicalValue::Number {
                    unscaled: 7,
                    scale: 0,
                }),
            ),
        },
    ];
    for test_case in test_cases {
        let fragment = test_case.expected_read.refusal.as_deref().unwrap_or("");
        assert_eq!(
            read_with_microseconds(
                (test_case.type_text, test_case.stored),
                test_case.finer,
                fragment
            ),
            test_case.expected_read,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_failure_message_holding_identifying_values_when_importing_then_the_result_stores_placeholders()
 {
    let test_cases = [
        StoredMessageTestCase {
            description: "an address and a workspace URL are masked",
            message: "[INVALID_PARAMETER_VALUE] Notify ops-team@example.com, see https://dbc-1a2b3c4d-5e6f.cloud.databricks.com/sql/history for details. SQLSTATE: 22023",
            expected_message: Some(
                "[INVALID_PARAMETER_VALUE] Notify <address>, see <url> for details. SQLSTATE: 22023",
            ),
        },
        StoredMessageTestCase {
            description: "a message holding nothing identifying is stored as written",
            message: "[ARITHMETIC_OVERFLOW] overflow. SQLSTATE: 22003",
            expected_message: Some("[ARITHMETIC_OVERFLOW] overflow. SQLSTATE: 22003"),
        },
    ];
    for test_case in test_cases {
        let fields = json!({"state": "FAILED", "error": {"error_code": "BAD_REQUEST", "message": test_case.message}});
        assert_eq!(
            stored_message(&fields).as_deref(),
            test_case.expected_message,
            "{}",
            test_case.description
        );
    }
}
