use sqlbabel_convert::duckdb::analysis::main::analyze_databricks::analyze_databricks;

use crate::analysis::tests::test_types::JsonReaderTestCase;

#[test]
fn given_a_jsonl_file_when_reading_objects_then_only_explicit_lines_preserve_each_document() {
    let test_cases = [
        JsonReaderTestCase {
            description: "automatic detection expands a single array despite the suffix",
            document: "[1,2]",
            expected_automatic_rows: &["1", "2"],
        },
        JsonReaderTestCase {
            description: "an object stays intact in either mode",
            document: r#"{"id": 3}"#,
            expected_automatic_rows: &[r#"{"id": 3}"#],
        },
    ];
    let db = duckdb::Connection::open_in_memory().expect("DuckDB opens");
    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("items.jsonl");
    for test_case in test_cases {
        std::fs::write(&path, format!("{}\n", test_case.document)).expect("write JSON document");
        let query = |file: &str, option: &str| {
            format!("SELECT json AS r FROM read_json_objects('{file}'{option})")
        };
        let rows = |option| {
            db.prepare(&query(&path.to_string_lossy().replace('\'', "''"), option))
                .expect("prepare reader")
                .query_map([], |row| row.get::<_, String>(0))
                .expect("read documents")
                .collect::<Result<Vec<_>, _>>()
                .expect("JSON rows")
        };
        let lines = ", format = 'newline_delimited'";
        assert_eq!(
            rows(""),
            test_case.expected_automatic_rows,
            "{}",
            test_case.description
        );
        assert_eq!(
            rows(lines),
            [test_case.document],
            "{}",
            test_case.description
        );
        let volume = "/Volumes/data/docs/files/items.jsonl";
        let refusal = analyze_databricks(&query(volume, "")).expect_err(test_case.description);
        assert!(refusal.reason.contains("read_json_objects can expand"));
        let converted = analyze_databricks(&query(volume, lines)).expect(test_case.description);
        assert_eq!(
            converted.sql,
            "SELECT CASE WHEN PARSE_JSON(TRIM(BOTH ' \\t\\r\\n' FROM `value`)) IS NOT NULL THEN TRIM(BOTH ' \\t\\r\\n' FROM `value`) END AS `r` FROM read_files('/Volumes/data/docs/files/items.jsonl', format => 'text') WHERE TRIM(BOTH ' \\t\\r\\n' FROM `value`) <> ''"
        );
    }
}
