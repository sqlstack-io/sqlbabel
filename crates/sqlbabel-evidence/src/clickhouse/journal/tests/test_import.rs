//! ClickHouse journal lines imported as results, and the lines that leave a case pending.

use serde_json::json;
use sqlbabel_compare::values::models::CanonicalValue;

use crate::clickhouse::journal::main::import_clickhouse_journal::import_clickhouse_journal;
use crate::clickhouse::journal::tests::helpers::import_twice;
use crate::clickhouse::journal::tests::test_types::{EffectImportTestCase, Import, ImportTestCase};
use crate::results::main::content_sha256::content_sha256;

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
                "columns": [{"name": "r", "type_name": "Array(Array(UInt8))"}],
                "rows": [["[[1, 2]]"]],
                "row_count": 1,
            }),
            expected_import: Import {
                rows: 1,
                errors: 0,
                errno: None,
                read_back: Some((
                    vec!["ARRAY(ARRAY(UINT8))".to_owned()],
                    vec![vec![CanonicalValue::Text("[[1, 2]]".to_owned())]],
                )),
                pending_reason: None,
                already_recorded: 1,
            },
        },
        ImportTestCase {
            description: "a UInt128 is read whole, up to its largest value",
            fields: json!({
                "state": "SUCCEEDED",
                "columns": [{"name": "r", "type_name": "UInt128"}],
                "rows": [["340282366920938463463374607431768211455"]],
                "row_count": 1,
            }),
            expected_import: Import {
                rows: 1,
                errors: 0,
                errno: None,
                read_back: Some((
                    vec!["UINT128".to_owned()],
                    vec![vec![CanonicalValue::WideInteger(
                        "340282366920938463463374607431768211455".to_owned(),
                    )]],
                )),
                pending_reason: None,
                already_recorded: 1,
            },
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

#[test]
fn given_an_effect_journal_line_when_imported_then_count_only_rows_the_statement_stored() {
    const HASH: &str = "0000000000000000000000000000000000000000000000000000000000000002";
    let statements = [
        "INSERT INTO `t` (`a`) SELECT 1",
        "ALTER TABLE `t` DELETE WHERE true",
    ];
    let probe = json!({"columns": [{"name": "a", "type_name": "Nullable(Int32)"}], "rows": [["1"]], "row_count": 1});
    let test_cases = [
        EffectImportTestCase {
            description: "an insert counts the rows it wrote and a mutation counts none",
            case_hash: HASH,
            statements: json!([{"state": "SUCCEEDED", "written_rows": 1}, {"state": "SUCCEEDED", "written_rows": 0}]),
            expected_receipt: Ok(vec![(Some(1), "INSERT"), (None, "ALTER TABLE DELETE")]),
        },
        EffectImportTestCase {
            description: "an insert without written_rows has no count to compare",
            case_hash: HASH,
            statements: json!([{"state": "SUCCEEDED"}, {"state": "SUCCEEDED", "written_rows": 0}]),
            expected_receipt: Err("no written_rows for a INSERT statement"),
        },
        EffectImportTestCase {
            description: "a line answering another case's setup is not this case's outcome",
            case_hash: "0000000000000000000000000000000000000000000000000000000000000003",
            statements: json!([{"state": "SUCCEEDED", "written_rows": 1}, {"state": "SUCCEEDED", "written_rows": 0}]),
            expected_receipt: Err("not this one"),
        },
    ];
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("temporary directory");
        let (pending, results) = (
            directory.path().join("pending"),
            directory.path().join("results"),
        );
        std::fs::create_dir_all(&pending).expect("pending directory");
        let source = statements.join("\n");
        let case = json!({
            "format": 1, "case_hash": HASH, "case_reference": "translation/dml/delete.toml#e001",
            "source_dialect": "clickhouse", "session_parameters": {}, "source_sql": source,
            "duckdb_version": "v2.0.1", "setup": ["CREATE TABLE `t` (`a` Nullable(Int32)) ENGINE = Memory"],
            "effect": {"statements": statements, "probes": ["SELECT * FROM `t`"], "parts": {
                "statements_sha256": "s", "setup_sha256": "u", "state_sha256": "p", "parameters_sha256": "q"}},
        });
        std::fs::write(pending.join(format!("{HASH}.json")), case.to_string())
            .expect("pending case");
        let line = json!({
            "key": "translation/dml/delete.toml#e001", "construct": "dd.dml.delete",
            "sql_sha256": content_sha256(source.as_bytes()), "recorded_at": "2026-12-23T00:00:00Z",
            "state": "SUCCEEDED",
            "effect": {"case_hash": test_case.case_hash, "statements": test_case.statements, "before": [probe], "after": [probe]},
        });
        let journal = directory.path().join("journal.jsonl");
        std::fs::write(&journal, line.to_string()).expect("journal");
        let summary = import_clickhouse_journal(&[journal], (&pending, &results), "26.1.12.23")
            .expect("the journal imports");
        let outcomes = |bytes: Vec<u8>| -> Vec<(Option<u64>, String)> {
            let receipt: serde_json::Value = serde_json::from_slice(&bytes).expect("receipt JSON");
            let listed = receipt["outcomes"].as_array().cloned().unwrap_or_default();
            listed
                .iter()
                .map(|o| {
                    (
                        o["affected_rows"].as_u64(),
                        o["command"].as_str().unwrap_or("").to_owned(),
                    )
                })
                .collect()
        };
        let receipt = std::fs::read(results.join(format!("{HASH}.effect.json")))
            .ok()
            .map(outcomes);
        let fragment = test_case.expected_receipt.as_ref().err().copied();
        let recorded = summary
            .not_recordable
            .first()
            .map(|(_, reason)| {
                fragment
                    .filter(|fragment| reason.contains(fragment))
                    .map_or_else(|| reason.clone(), str::to_owned)
            })
            .map_or_else(|| Ok(receipt.unwrap_or_default()), Err);
        let expected = test_case
            .expected_receipt
            .as_ref()
            .map(|listed| {
                listed
                    .iter()
                    .map(|(n, c)| (*n, (*c).to_owned()))
                    .collect::<Vec<_>>()
            })
            .map_err(|fragment| (*fragment).to_owned());
        assert_eq!(recorded, expected, "{}", test_case.description);
        assert_eq!(
            summary.effects,
            usize::from(test_case.expected_receipt.is_ok()),
            "{}",
            test_case.description
        );
    }
}
