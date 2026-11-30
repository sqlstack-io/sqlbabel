use sqlbabel_evidence::cases::main::load_cases::load_cases;
use sqlbabel_evidence::verify::models::Conversion;
use sqlbabel_evidence::verify::types::CaseConverter;
use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::analysis::models::PipelineConverter;

/// A SQLite case binding a number, a name and a blob, the name numbered after ?1 as SQLite numbers it.
const BOUND_CASE: &str = r#"category = "translation"
construct = "sl.expressions.expr.parameters"
session_profile = "sqlite-default-v1"

[[case]]
id = "t001"
description = "d"
columns = [{ name = "x1", type = "integer" }]
rows = [["1"]]
query = "SELECT ?1 / 2 AS a, :t || 'x' AS b, ?3 AS c FROM input"
order = "bag"
binding = [{ marker = "?1", value = "7" }, { marker = ":t", value = "'ab'" }, { marker = "?3", value = "x'00ff'" }]
tags = ["type-combination"]
"#;

#[test]
fn given_a_sqlite_case_binding_parameters_when_converted_and_replayed_then_duckdb_computes_with_each_value_in_its_storage_class()
 {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let policy = load_policy(&root.join("crates/sqlbabel-policy/policy-sqlite.toml"))
        .expect("the policy loads");
    let directory = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(directory.path().join("case.toml"), BOUND_CASE).expect("the case file writes");
    let cases = load_cases(directory.path(), &policy).expect("the case loads");
    let converter = PipelineConverter::default();

    let Conversion::Converted { sql, setup, .. } = converter.convert(&cases[0]) else {
        panic!("the bound case converts");
    };
    let connection = duckdb::Connection::open_in_memory().expect("DuckDB opens");
    for statement in &setup {
        connection
            .execute_batch(statement)
            .expect("the statement prepares");
    }
    let row: (i64, String, Vec<u8>) = connection
        .query_row(&sql, [], |found| {
            Ok((found.get(0)?, found.get(1)?, found.get(2)?))
        })
        .expect("the prepared statement runs with the case's values");

    assert_eq!(
        row,
        (3, "abx".to_owned(), vec![0x00, 0xff]),
        "{setup:?} {sql}"
    );
    assert_eq!(
        converter.source_types(&cases[0]),
        Some(vec![
            "INTEGER".to_owned(),
            "TEXT".to_owned(),
            "BLOB".to_owned()
        ])
    );
}

#[test]
fn given_sql_the_formatter_refuses_when_verify_lays_it_out_then_only_a_bound_case_execution_counts_as_its_own_layout()
 {
    let test_cases = [
        (
            "a bound case's one-line execution is its own layout",
            "EXECUTE bound(CAST(7 AS BIGINT), 'x')",
            true,
        ),
        (
            "a line the formatter refuses still fails",
            "SELECT 1 +",
            false,
        ),
        (
            "an execution of another prepared statement still fails",
            "EXECUTE other(CAST(7 AS BIGINT))",
            false,
        ),
        (
            "a bound execution over two lines still fails",
            "EXECUTE bound(1,\n2)",
            false,
        ),
    ];
    let converter = PipelineConverter::default();
    for (description, sql, expected_own_layout) in test_cases {
        let laid_out = converter.laid_out(sql);

        assert_eq!(
            laid_out.as_deref() == Ok(sql),
            expected_own_layout,
            "{description}: {laid_out:?}"
        );
        assert_eq!(laid_out.is_err(), !expected_own_layout, "{description}");
    }
}
