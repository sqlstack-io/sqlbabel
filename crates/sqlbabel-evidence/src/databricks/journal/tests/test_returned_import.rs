//! The rows a Databricks effect statement returned, imported with the names the case ran under written as its own.

use crate::databricks::journal::tests::helpers::{failed_import, returned_import, run_names};
use crate::databricks::journal::tests::test_types::{FailedImportTestCase, ReturnedImportTestCase};

#[test]
fn given_rows_an_effect_statement_returned_when_imported_then_only_the_case_s_own_names_are_rewritten()
 {
    let test_cases = [
        ReturnedImportTestCase {
            description: "an isolated control schema imports under the same case name",
            columns: &["databaseName"],
            rows: &[&[Some("sqb_ctrl_0123456789abcdef0123")]],
            names: serde_json::json!({"schema":"sqb_ctrl_0123456789abcdef0123","home_catalog":"workspace","created":{}}),
            expected_rows: &[&["<case_schema>"]],
            expected_refusals: &[],
        },
        ReturnedImportTestCase {
            description: "a control prefix without a lowercase hexadecimal suffix cannot claim ownership",
            columns: &["databaseName"],
            rows: &[&[Some("sqb_ctrl_0123456789ABCDEF0123")]],
            names: serde_json::json!({"schema":"sqb_ctrl_0123456789ABCDEF0123","home_catalog":"workspace","created":{}}),
            expected_rows: &[],
            expected_refusals: &[
                "the case ran in schema `sqb_ctrl_0123456789ABCDEF0123`, not one of the recorder's",
            ],
        },
        ReturnedImportTestCase {
            description: "a different control's schema must never leak into a receipt",
            columns: &["databaseName"],
            rows: &[&[Some("sqb_ctrl_0123456789abcdef0123")]],
            names: run_names(),
            expected_rows: &[],
            expected_refusals: &[
                "statement 1: a returned cell `sqb_ctrl_0123456789abcdef0123` names an object of another run or case",
            ],
        },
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
            description: "the functions SHOW USER FUNCTIONS lists import qualified by the case's own names",
            columns: &["function"],
            rows: &[
                &[Some("workspace.sqb_e2_r1_a0001.f")],
                &[Some("workspace.sqb_e2_r1_a0001_s1.f1")],
            ],
            names: run_names(),
            expected_rows: &[
                &["<home_catalog>.<case_schema>.f"],
                &["<home_catalog>.s1.f1"],
            ],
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
                "statement 1: a returned cell holds an address, a path or an id, which evidence never records",
            ],
        },
        ReturnedImportTestCase {
            description: "a storage path with one slash fails the import",
            columns: &["col_name", "data_type"],
            rows: &[&[Some("Location"), Some("file:/tmp/warehouse")]],
            names: run_names(),
            expected_rows: &[],
            expected_refusals: &[
                "statement 1: a returned cell holds an address, a path or an id, which evidence never records",
            ],
        },
        ReturnedImportTestCase {
            description: "a column naming an owner fails the import, whatever it holds",
            columns: &["tableName", "owner"],
            rows: &[&[Some("t"), Some("recorder")]],
            names: run_names(),
            expected_rows: &[],
            expected_refusals: &[
                "statement 1: the returned rows hold column `owner`, which names a person, a service or compute, never recorded",
            ],
        },
        ReturnedImportTestCase {
            description: "a pipeline id in a returned cell fails the import",
            columns: &["col_name", "data_type"],
            rows: &[&[
                Some("Pipeline"),
                Some("0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d"),
            ]],
            names: run_names(),
            expected_rows: &[],
            expected_refusals: &[
                "statement 1: a returned cell holds an address, a path or an id, which evidence never records",
            ],
        },
        ReturnedImportTestCase {
            description: "a schema's description imports with its owner, location and time written as listed facts, and its names as the case's",
            columns: &["database_description_item", "database_description_value"],
            rows: &[
                &[Some("Catalog Name"), Some("workspace")],
                &[Some("Namespace Name"), Some("sqb_e2_r1_a0001_s1")],
                &[Some("Comment"), Some("c")],
                &[
                    Some("Location"),
                    Some("s3://bucket/__unitystorage/schemas/0a1b"),
                ],
                &[Some("Owner"), Some("someone@example.com")],
                &[Some("Created Time"), Some("Thu Dec 03 15:27:43 UTC 2026")],
            ],
            names: run_names(),
            expected_rows: &[
                &["Catalog Name", "<home_catalog>"],
                &["Namespace Name", "s1"],
                &["Comment", "c"],
                &["Location", "<location>"],
                &["Owner", "<owner>"],
                &["Created Time", "<time>"],
            ],
            expected_refusals: &[],
        },
        ReturnedImportTestCase {
            description: "a table's extended listing imports with each listed line written and every other line as returned",
            columns: &["database", "tableName", "isTemporary", "information"],
            rows: &[&[
                Some("sqb_e2_r1_a0001"),
                Some("t"),
                Some("false"),
                Some(
                    "Catalog: workspace\nDatabase: sqb_e2_r1_a0001\nTable: t\nOwner: someone@example.com\nCreated Time: Thu Dec 03 15:27:43 UTC 2026\nType: MANAGED\nLocation: s3://bucket/__unitystorage/tables/0a1b\nProvider: delta",
                ),
            ]],
            names: run_names(),
            expected_rows: &[&[
                "<case_schema>",
                "t",
                "false",
                "Catalog: <home_catalog>\nDatabase: <case_schema>\nTable: t\nOwner: <owner>\nCreated Time: <time>\nType: MANAGED\nLocation: <location>\nProvider: delta",
            ]],
            expected_refusals: &[],
        },
        ReturnedImportTestCase {
            description: "a fact naming the home catalog in prose keeps its text, as a name column does",
            columns: &["info_name", "info_value"],
            rows: &[&[Some("Comment"), Some("the workspace default")]],
            names: run_names(),
            expected_rows: &[&["Comment", "the workspace default"]],
            expected_refusals: &[],
        },
        ReturnedImportTestCase {
            description: "an address in a fact no list names still fails the import",
            columns: &["info_name", "info_value"],
            rows: &[&[Some("Comment"), Some("someone@example.com")]],
            names: run_names(),
            expected_rows: &[],
            expected_refusals: &[
                "statement 1: a returned cell holds an address, a path or an id, which evidence never records",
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

#[test]
fn given_an_effect_statement_failing_with_identifying_values_when_imported_then_its_message_holds_the_case_s_names_and_placeholders()
 {
    let test_cases = [
        FailedImportTestCase {
            description: "a permission error naming a principal, a request and the case's schema",
            message: "[RequestId=4c1f9a2e-0b7d-4e5a-9c3b-2f8e6d1a7b90 ErrorClass=PERMISSION_DENIED] Principal 'recorder-bot@example.com' does not have USE SCHEMA on Schema 'workspace.sqb_e2_r1_a0001'. SQLSTATE: 42000",
            expected_rows: &[&[
                "[RequestId=<id> ErrorClass=PERMISSION_DENIED] Principal '<principal>' does not have USE SCHEMA on Schema '<home_catalog>.<case_schema>'. SQLSTATE: 42000",
            ]],
            expected_refusals: &[],
        },
        FailedImportTestCase {
            description: "a pipeline error with its update, its pipeline and an event-log URL on the workspace host",
            message: "[PIPELINE_UPDATE_FAILED] Update 9f8e7d6c-5b4a-4321-8fed-cba987654321 of pipeline 0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d failed; see https://dbc-1a2b3c4d-5e6f.cloud.databricks.com/pipelines/0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d/updates/9f8e7d6c-5b4a-4321-8fed-cba987654321?o=1234567890123456 for the event log. SQLSTATE: 42000",
            expected_rows: &[&[
                "[PIPELINE_UPDATE_FAILED] Update <id> of pipeline <id> failed; see <url> for the event log. SQLSTATE: 42000",
            ]],
            expected_refusals: &[],
        },
        FailedImportTestCase {
            description: "a warehouse id, a cluster id and a storage path",
            message: "[NOT_SUPPORTED_WITH_DB_SQL] LOAD DATA from dbfs:/tmp/in is not supported on SQL warehouse 0123456789abcdef; run it on cluster 1203-041522-abcd1234 instead. SQLSTATE: 0A000",
            expected_rows: &[&[
                "[NOT_SUPPORTED_WITH_DB_SQL] LOAD DATA from <url> is not supported on SQL warehouse <id>; run it on cluster <cluster> instead. SQLSTATE: 0A000",
            ]],
            expected_refusals: &[],
        },
        FailedImportTestCase {
            description: "the run's schema and a schema the case created are written as the case's own",
            message: "[TABLE_OR_VIEW_NOT_FOUND] The table or view `workspace`.`sqb_e2_r1_a0001_s1`.`u` cannot be found. SQLSTATE: 42P01",
            expected_rows: &[&[
                "[TABLE_OR_VIEW_NOT_FOUND] The table or view `<home_catalog>`.`s1`.`u` cannot be found. SQLSTATE: 42P01",
            ]],
            expected_refusals: &[],
        },
        FailedImportTestCase {
            description: "the home catalog is the case's only as an identifier, and the same word in prose stays",
            message: "[INVALID_PARAMETER_VALUE] The workspace default applies to `workspace`.`sqb_e2_r1_a0001`.`t` and 'workspace.sqb_e2_r1_a0001'. SQLSTATE: 22023",
            expected_rows: &[&[
                "[INVALID_PARAMETER_VALUE] The workspace default applies to `<home_catalog>`.`<case_schema>`.`t` and '<home_catalog>.<case_schema>'. SQLSTATE: 22023",
            ]],
            expected_refusals: &[],
        },
        FailedImportTestCase {
            description: "a storage path with an upper-case scheme is masked",
            message: "[INVALID_PARAMETER_VALUE] Cannot read S3://bucket/key/part-0 as Delta. SQLSTATE: 22023",
            expected_rows: &[&[
                "[INVALID_PARAMETER_VALUE] Cannot read <url> as Delta. SQLSTATE: 22023",
            ]],
            expected_refusals: &[],
        },
        FailedImportTestCase {
            description: "a workspace id and a hex request id are masked, and a hex checksum stays",
            message: "[INVALID_PARAMETER_VALUE] Table `t` in workspace 1234567890123456 is not shared, checksum 00112233445566778899aabbccddeeff (Request ID: 0a1b2c3d4e5f60718293a4b5c6d7e8f9). SQLSTATE: 22023",
            expected_rows: &[&[
                "[INVALID_PARAMETER_VALUE] Table `t` in workspace <id> is not shared, checksum 00112233445566778899aabbccddeeff (Request ID: <id>). SQLSTATE: 22023",
            ]],
            expected_refusals: &[],
        },
        FailedImportTestCase {
            description: "the home catalog unquoted before a dot is the case's, and at a sentence's end stays",
            message: "[INVALID_PARAMETER_VALUE] Cannot drop workspace.sqb_e2_r1_a0001.u and keep (workspace.sqb_e2_r1_a0001) in the workspace. SQLSTATE: 22023",
            expected_rows: &[&[
                "[INVALID_PARAMETER_VALUE] Cannot drop <home_catalog>.<case_schema>.u and keep (<home_catalog>.<case_schema>) in the workspace. SQLSTATE: 22023",
            ]],
            expected_refusals: &[],
        },
        FailedImportTestCase {
            description: "another run's schema inside a path is refused, not masked away with the path",
            message: "[INVALID_PARAMETER_VALUE] Cannot read dbfs:/tmp/sqb_e2_r1_a0002/part-0. SQLSTATE: 22023",
            expected_rows: &[],
            expected_refusals: &["the error message names an object of another run or case"],
        },
        FailedImportTestCase {
            description: "another run's schema leaves the case pending",
            message: "[TABLE_OR_VIEW_NOT_FOUND] The table or view `workspace`.`sqb_e2_r1_a0002`.`t` cannot be found. SQLSTATE: 42P01",
            expected_rows: &[],
            expected_refusals: &["the error message names an object of another run or case"],
        },
    ];
    for test_case in test_cases {
        let imported = failed_import(test_case.message, run_names());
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
