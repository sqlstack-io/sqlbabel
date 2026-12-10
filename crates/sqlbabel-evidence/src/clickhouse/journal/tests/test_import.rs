//! ClickHouse journal lines imported as results, and the lines that leave a case pending.

use serde_json::json;
use sqlbabel_compare::values::models::CanonicalValue;

use crate::clickhouse::journal::tests::helpers::import_twice;
use crate::clickhouse::journal::tests::test_types::{Import, ImportTestCase};

#[test]
fn given_a_clickhouse_journal_line_when_imported_then_only_case_outcomes_are_recorded_once() {
    let pending = |reason: &str| Import {
        rows: 0,
        errors: 0,
        errno: None,
        read_back: None,
        pending_reason: Some(reason.to_owned()),
        already_recorded: 0,
    };
    let failed = |code: i64, name: &str, message: &str| json!({"state": "FAILED", "error": {"code": code, "name": name, "message": message}});
    let test_cases = [
        ImportTestCase {
            description: "rows are recorded as text under their canonical type name, read back by it, and a second import leaves them",
            fields: json!({
                "state": "SUCCEEDED",
                "columns": [{"name": "r", "type_name": "Nullable(Decimal(9, 2))"}],
                "rows": [["1.5"], [null]],
                "row_count": 2,
            }),
            expected_import: Import {
                rows: 1,
                errors: 0,
                errno: None,
                read_back: Some((
                    vec!["DECIMAL(9,2)".to_owned()],
                    vec![
                        vec![CanonicalValue::Number {
                            unscaled: 15,
                            scale: 1,
                        }],
                        vec![CanonicalValue::Null],
                    ],
                )),
                pending_reason: None,
                already_recorded: 1,
            },
        },
        ImportTestCase {
            description: "a division by zero is the case's outcome, its code kept as the error number",
            fields: failed(153, "ILLEGAL_DIVISION", "Division by zero"),
            expected_import: Import {
                rows: 0,
                errors: 1,
                errno: Some(153),
                read_back: None,
                pending_reason: None,
                already_recorded: 1,
            },
        },
        ImportTestCase {
            description: "an illegal column, no kind's code but on the allow-list, is the case's outcome",
            fields: failed(44, "ILLEGAL_COLUMN", "Illegal column"),
            expected_import: Import {
                rows: 0,
                errors: 1,
                errno: Some(44),
                read_back: None,
                pending_reason: None,
                already_recorded: 1,
            },
        },
        ImportTestCase {
            description: "a timeout depends on the server, not the case",
            fields: failed(
                159,
                "TIMEOUT_EXCEEDED",
                "no answer in 15 s, server restarted",
            ),
            expected_import: pending("code 159 TIMEOUT_EXCEEDED"),
        },
        ImportTestCase {
            description: "a memory limit depends on the server, not the case",
            fields: failed(241, "MEMORY_LIMIT_EXCEEDED", "Memory limit exceeded"),
            expected_import: pending("code 241"),
        },
        ImportTestCase {
            description: "a journal holding fewer rows than the server returned is incomplete",
            fields: json!({
                "state": "SUCCEEDED",
                "columns": [{"name": "r", "type_name": "UInt8"}],
                "rows": [["1"]],
                "row_count": 2,
            }),
            expected_import: pending("holds 1 rows where the server returned Some(2)"),
        },
        ImportTestCase {
            description: "rows of a type no other kind reads are recorded as text under its canonical name, which no DuckDB type equals",
            fields: json!({
                "state": "SUCCEEDED",
                "columns": [{"name": "r", "type_name": "Array(UInt8)"}],
                "rows": [["[1, 2]"]],
                "row_count": 1,
            }),
            expected_import: Import {
                rows: 1,
                errors: 0,
                errno: None,
                read_back: Some((
                    vec!["ARRAY(UINT8)".to_owned()],
                    vec![vec![CanonicalValue::Text("[1, 2]".to_owned())]],
                )),
                pending_reason: None,
                already_recorded: 1,
            },
        },
        ImportTestCase {
            description: "a UInt128 is read as a 38-digit decimal, as an Int128 is",
            fields: json!({
                "state": "SUCCEEDED",
                "columns": [{"name": "r", "type_name": "UInt128"}],
                "rows": [["340282366920938463463374607431768211455"]],
                "row_count": 1,
            }),
            expected_import: pending("is no Int128 a 38-digit decimal holds"),
        },
    ];
    for test_case in test_cases {
        let fragment = test_case.expected_import.pending_reason.as_deref();
        assert_eq!(
            import_twice(&test_case.fields, fragment),
            test_case.expected_import,
            "{}",
            test_case.description
        );
    }
}
