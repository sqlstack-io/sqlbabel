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
            expected: Ok(vec![vec![Some("s1")]]),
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
            expected: Ok(vec![vec![
                Some("<home_catalog>"),
                Some("<case_schema>"),
                Some("<home_catalog>.<case_schema>"),
            ]]),
        },
        ReturnedImportTestCase {
            description: "a column naming no schema keeps its text, even the home catalog's name",
            columns: &["col_name", "s1"],
            rows: &[
                &[Some("workspace"), Some("s1")],
                &[None, Some("workspace_x")],
            ],
            names: run_names(),
            expected: Ok(vec![
                vec![Some("workspace"), Some("s1")],
                vec![None, Some("workspace_x")],
            ]),
        },
        ReturnedImportTestCase {
            description: "a name only beginning with the case's schema is another object and stays",
            columns: &["databaseName"],
            rows: &[&[Some("workspace_archive")]],
            names: run_names(),
            expected: Ok(vec![vec![Some("workspace_archive")]]),
        },
        ReturnedImportTestCase {
            description: "another case's schema fails the import",
            columns: &["databaseName"],
            rows: &[&[Some("sqb_e2_r1_a0002")]],
            names: run_names(),
            expected: Err("names an object of another run or case"),
        },
        ReturnedImportTestCase {
            description: "a schema the recorder named otherwise than the case's schema and its name fails the import",
            columns: &["databaseName"],
            rows: &[&[Some("s1")]],
            names: serde_json::json!({ "home_catalog": "workspace", "schema": "sqb_e2_r1_a0001", "created": { "s1": "elsewhere" } }),
            expected: Err("where a case's own schema or catalog is `s<n>` or `c<n>`"),
        },
        ReturnedImportTestCase {
            description: "an owner's address fails the import",
            columns: &["info_value"],
            rows: &[&[Some("someone@example.com")]],
            names: run_names(),
            expected: Err("holds an address or a path"),
        },
        ReturnedImportTestCase {
            description: "a journal without the names the case ran under leaves it pending",
            columns: &["databaseName"],
            rows: &[&[Some("sqb_e2_r1_a0001_s1")]],
            names: serde_json::Value::Null,
            expected: Err("records no names the case ran under"),
        },
    ];
    for test_case in test_cases {
        let imported = returned_import(test_case.columns, test_case.rows, test_case.names);
        let observed: Result<Vec<Vec<Option<&str>>>, &str> = match (&imported, &test_case.expected)
        {
            (Ok(rows), _) => Ok(rows
                .iter()
                .map(|row| row.iter().map(Option::as_deref).collect())
                .collect()),
            (Err(reason), Err(fragment)) if reason.contains(fragment) => Err(fragment),
            (Err(reason), _) => Err(reason.as_str()),
        };
        assert_eq!(observed, test_case.expected, "{}", test_case.description);
    }
}
