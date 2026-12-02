//! Databricks effect journal lines imported as receipts, and the lines that leave a case pending.

use crate::databricks::journal::tests::helpers::effect_import;
use crate::databricks::journal::tests::test_types::EffectImportTestCase;

#[test]
fn given_databricks_effect_journal_lines_when_imported_then_each_answers_only_its_own_case() {
    let test_cases = [
        EffectImportTestCase {
            description: "a full answer writes the receipt, its probe files and the metadata, and no other case's",
            outcomes: 1,
            own_hash: true,
            statement_error: None,
            expected_effects: 1,
            expected_pending: 0,
            expected_receipt: true,
        },
        EffectImportTestCase {
            description: "an answer missing a statement's outcome leaves the case pending",
            outcomes: 0,
            own_hash: true,
            statement_error: None,
            expected_effects: 0,
            expected_pending: 1,
            expected_receipt: false,
        },
        EffectImportTestCase {
            description: "an answer the recorder ran for another pending case, as after an edit to the case, leaves it pending",
            outcomes: 1,
            own_hash: false,
            statement_error: None,
            expected_effects: 0,
            expected_pending: 1,
            expected_receipt: false,
        },
        EffectImportTestCase {
            description: "a statement failing with an error of the case's own SQL is recorded in the receipt",
            outcomes: 1,
            own_hash: true,
            statement_error: Some(
                "[CAST_INVALID_INPUT] The value 'x' of the type \"STRING\" cannot be cast to \"INT\". SQLSTATE: 22018",
            ),
            expected_effects: 1,
            expected_pending: 0,
            expected_receipt: true,
        },
        EffectImportTestCase {
            description: "a statement failing with an error answering the recording's environment leaves the case pending",
            outcomes: 1,
            own_hash: true,
            statement_error: Some(
                "[INTERNAL_ERROR] The Spark SQL phase optimization failed with an internal error. SQLSTATE: XX000",
            ),
            expected_effects: 0,
            expected_pending: 1,
            expected_receipt: false,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            effect_import(
                test_case.outcomes,
                test_case.own_hash,
                test_case.statement_error
            ),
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
