//! The rows a Databricks effect statement returned, imported with the names the case ran under written as its own.

use crate::databricks::journal::tests::helpers::{returned_import, run_names};
use crate::databricks::journal::tests::test_types::ReturnedImportTestCase;

#[test]
fn given_rows_an_effect_statement_returned_when_imported_then_only_the_case_s_own_names_are_rewritten()
 {
    let test_cases = [
        ReturnedImportTestCase {
            description: "a schema the case created imports as its case name",
            columns: &["databaseName"],
            rows: &[&[Some("sqb_e2_r1_a0001_s1")]],
            names: run_names(),
            expected_rows: &[&["s1"]],
            expected_refusals: &[],
        },
        ReturnedImportTestCase {
            description: "the home catalog and the case's schema, whole cells and dot-separated parts",
            columns: &["catalog_name", "schema_name", "table_schema"],
            rows: &[&[
                Some("workspace"),
                Some("sqb_e2_r1_a0001"),
                Some("workspace.sqb_e2_r1_a0001"),
            ]],
            names: run_names(),
            expected_rows: &[&[
                "<home_catalog>",
                "<case_schema>",
                "<home_catalog>.<case_schema>",
            ]],
            expected_refusals: &[],
        },
        ReturnedImportTestCase {
            description: "a column naming no schema keeps its text, even the home catalog's name",
            columns: &["col_name", "s1"],
            rows: &[
                &[Some("workspace"), Some("s1")],
                &[None, Some("workspace_x")],
            ],
            names: run_names(),
            expected_rows: &[&["workspace", "s1"], &["NULL", "workspace_x"]],
            expected_refusals: &[],
        },
        ReturnedImportTestCase {
            description: "a name only beginning with the case's schema is another object and stays",
            columns: &["databaseName"],
            rows: &[&[Some("workspace_archive")]],
            names: run_names(),
            expected_rows: &[&["workspace_archive"]],
            expected_refusals: &[],
        },
        ReturnedImportTestCase {
            description: "another case's schema fails the import",
            columns: &["databaseName"],
            rows: &[&[Some("sqb_e2_r1_a0002")]],
            names: run_names(),
            expected_rows: &[],
            expected_refusals: &[
                "statement 1: a returned cell `sqb_e2_r1_a0002` names an object of another run or case",
            ],
        },
        ReturnedImportTestCase {
            description: "a schema the recorder named otherwise than the case's schema and its name fails the import",
            columns: &["databaseName"],
            rows: &[&[Some("s1")]],
            names: serde_json::json!({ "home_catalog": "workspace", "schema": "sqb_e2_r1_a0001", "created": { "s1": "elsewhere" } }),
            expected_rows: &[],
            expected_refusals: &[
                "the recorder names `s1` as `elsewhere`, where a case's own schema or catalog is `s<n>` or `c<n>`, run as its schema followed by `_` and that name",
            ],
        },
        ReturnedImportTestCase {
            description: "an owner's address fails the import",
            columns: &["info_value"],
            rows: &[&[Some("someone@example.com")]],
            names: run_names(),
            expected_rows: &[],
            expected_refusals: &[
                "statement 1: a returned cell holds an address or a path, which evidence never records",
            ],
        },
        ReturnedImportTestCase {
            description: "a journal without the names the case ran under leaves it pending",
            columns: &["databaseName"],
            rows: &[&[Some("sqb_e2_r1_a0001_s1")]],
            names: serde_json::Value::Null,
            expected_rows: &[],
            expected_refusals: &[
                "the journal records no names the case ran under, for a case recording the rows its statements return",
            ],
        },
    ];
    for test_case in test_cases {
        let imported = returned_import(test_case.columns, test_case.rows, test_case.names);
        assert_eq!(
            imported.rows, test_case.expected_rows,
            "{}",
            test_case.description
        );
        assert_eq!(
            imported.refusals, test_case.expected_refusals,
            "{}",
            test_case.description
        );
    }
}
