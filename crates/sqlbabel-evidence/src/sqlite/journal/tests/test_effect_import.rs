//! SQLite effect journal lines imported as receipts, and the lines that leave a case pending.

use crate::sqlite::journal::tests::helpers::effect_import;
use crate::sqlite::journal::tests::test_types::EffectImportTestCase;

#[test]
fn given_sqlite_effect_journal_lines_when_imported_then_each_answers_only_its_own_case() {
    let test_cases = [
        EffectImportTestCase {
            description: "a full answer writes the receipt, its probe files and the metadata, and no other case's",
            statement: r#"{"state": "SUCCEEDED", "command": "INSERT", "affected_rows": 1}"#,
            own_hash: true,
            expected_effects: 1,
            expected_pending: 0,
            expected_receipt: true,
        },
        EffectImportTestCase {
            description: "an error SQLite raised as the statement ran is the statement's outcome",
            statement: r#"{"state": "FAILED", "error": {"code": 2067, "message": "UNIQUE constraint failed: t.a", "phase": "step"}}"#,
            own_hash: true,
            expected_effects: 1,
            expected_pending: 0,
            expected_receipt: true,
        },
        EffectImportTestCase {
            description: "an error SQLite raised while preparing the statement is the case's fault and leaves it pending",
            statement: r#"{"state": "FAILED", "error": {"code": 1, "message": "no such table: s", "phase": "prepare"}}"#,
            own_hash: true,
            expected_effects: 0,
            expected_pending: 1,
            expected_receipt: false,
        },
        EffectImportTestCase {
            description: "rows a statement returned, which the case does not record, leave it pending",
            statement: r#"{"state": "SUCCEEDED", "command": "INSERT", "affected_rows": 1, "returned": {"columns": ["a"], "rows": [["integer:2"]], "row_count": 1}}"#,
            own_hash: true,
            expected_effects: 0,
            expected_pending: 1,
            expected_receipt: false,
        },
        EffectImportTestCase {
            description: "an answer the recorder ran for another pending case, as after an edit to the case, leaves it pending",
            statement: r#"{"state": "SUCCEEDED", "command": "INSERT", "affected_rows": 1}"#,
            own_hash: false,
            expected_effects: 0,
            expected_pending: 1,
            expected_receipt: false,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            effect_import(test_case.statement, test_case.own_hash),
            (
                test_case.expected_effects,
                test_case.expected_pending,
                false,
                test_case.expected_receipt
            ),
            "{}",
            test_case.description
        );
    }
}
