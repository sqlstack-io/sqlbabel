//! One reader for every adapter, with explicit refusal when its parser isn't compiled.

use crate::parsing::tests::test_types::{
    NativeReaderTestCase, NativeTreeTestCase, UnknownAdapterTestCase,
};
use crate::{Dialect, adapter_dialect, dialect_name, parse_native};
use sqlbabel_syntax::{Expression, ExpressionWalk};

#[test]
fn given_an_adapter_when_reading_sql_then_only_its_native_grammar_is_used() {
    let test_cases = [
        NativeReaderTestCase {
            description: "Snowflake",
            adapters: &["snowflake", "sf.sql"],
            expected_dialect: Dialect::Snowflake,
            expected_enabled: true,
            sql: "SELECT payload:k::VARCHAR FROM events",
        },
        NativeReaderTestCase {
            description: "DuckDB",
            adapters: &["duckdb", "duckdb.sql", "motherduck"],
            expected_dialect: Dialect::DuckDB,
            expected_enabled: cfg!(feature = "duckdb"),
            sql: "FROM orders SELECT * EXCLUDE (id)",
        },
        NativeReaderTestCase {
            description: "PostgreSQL",
            adapters: &["postgres", "PostgreSQL", "pg.sql"],
            expected_dialect: Dialect::PostgreSQL,
            expected_enabled: cfg!(feature = "postgres"),
            sql: "SELECT DISTINCT ON (id) id FROM orders",
        },
        NativeReaderTestCase {
            description: "SQLite",
            adapters: &["sqlite"],
            expected_dialect: Dialect::SQLite,
            expected_enabled: cfg!(feature = "sqlite"),
            sql: "SELECT [id] FROM [orders] INDEXED BY idx",
        },
        NativeReaderTestCase {
            description: "BigQuery",
            adapters: &["bigquery", "bq.sql"],
            expected_dialect: Dialect::BigQuery,
            expected_enabled: cfg!(feature = "bigquery"),
            sql: "SELECT * EXCEPT (id) FROM `p.d.orders`",
        },
        NativeReaderTestCase {
            description: "ClickHouse",
            adapters: &["clickhouse", "clickhouse.sql"],
            expected_dialect: Dialect::ClickHouse,
            expected_enabled: cfg!(feature = "clickhouse"),
            sql: "SELECT id FROM orders PREWHERE id > 0",
        },
        NativeReaderTestCase {
            description: "Databricks",
            adapters: &["databricks", "databricks.sql"],
            expected_dialect: Dialect::Databricks,
            expected_enabled: cfg!(feature = "databricks"),
            sql: "SELECT * FROM orders VERSION AS OF 2",
        },
        NativeReaderTestCase {
            description: "SQL Server",
            adapters: &["sqlserver", "tsql", "mssql", "ms.sql"],
            expected_dialect: Dialect::SqlServer,
            expected_enabled: cfg!(feature = "sqlserver"),
            sql: "SELECT TOP (2) [id] FROM [orders]",
        },
    ];
    for test_case in test_cases {
        let dialect = test_case.expected_dialect;
        assert_eq!(dialect_name(dialect), test_case.description);
        for adapter in test_case.adapters {
            assert_eq!(
                adapter_dialect(adapter),
                Some(test_case.expected_dialect),
                "{}: {adapter}",
                test_case.description
            );
        }
        let result = parse_native(test_case.sql, dialect);
        assert_eq!(
            result
                .as_ref()
                .map(|parsed| (parsed.statements.len(), parsed.gaps.len()))
                .map_err(|error| error.message.clone()),
            test_case
                .expected_enabled
                .then_some((1, 0))
                .ok_or_else(|| format!("{} parser is not enabled", test_case.description)),
            "{}",
            test_case.description
        );
        let error =
            parse_native("SELECT 'é';\nSELECT )", dialect).expect_err(test_case.description);
        assert_eq!(
            error
                .location
                .map(|location| (location.start, location.line)),
            test_case.expected_enabled.then_some((19, 2)),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_unknown_adapter_when_resolving_then_no_dialect_is_substituted() {
    let test_cases = [
        UnknownAdapterTestCase {
            description: "no PostgreSQL substitution",
            name: "redshift",
            expected_dialect: None,
        },
        UnknownAdapterTestCase {
            description: "no implicit default",
            name: "",
            expected_dialect: None,
        },
        UnknownAdapterTestCase {
            description: "a non-SQL asset",
            name: "sf.seed",
            expected_dialect: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            adapter_dialect(test_case.name),
            test_case.expected_dialect,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_native_syntax_when_reading_then_paths_gaps_and_nested_statements_survive() {
    let test_cases = [
        NativeTreeTestCase {
            description: "plain object",
            sql: "SELECT {'k': v}",
            dialect: Dialect::Snowflake,
            expected_statements: 1,
            expected_gaps: &[],
            expected_nested: &[],
            expected_path: false,
        },
        NativeTreeTestCase {
            description: "column path",
            sql: "SELECT payload:k",
            dialect: Dialect::Snowflake,
            expected_statements: 1,
            expected_gaps: &[],
            expected_nested: &[],
            expected_path: true,
        },
        NativeTreeTestCase {
            description: "object path",
            sql: "SELECT {'k': v}:k",
            dialect: Dialect::Snowflake,
            expected_statements: 1,
            expected_gaps: &[],
            expected_nested: &[],
            expected_path: true,
        },
        NativeTreeTestCase {
            description: "opaque statement after a block with internal separators",
            sql: "BEGIN SELECT 'é'; RETURN 2; END; GET @stage file:///tmp/; SELECT 3",
            dialect: Dialect::Snowflake,
            expected_statements: 3,
            expected_gaps: &[("opaque_statement", "GET @stage file:///tmp/")],
            expected_nested: &[],
            expected_path: false,
        },
        #[cfg(feature = "duckdb")]
        NativeTreeTestCase {
            description: "opaque command after multibyte text",
            sql: "SELECT 'é'; REGISTER r1",
            dialect: Dialect::DuckDB,
            expected_statements: 2,
            expected_gaps: &[("register", "REGISTER r1")],
            expected_nested: &[],
            expected_path: false,
        },
        #[cfg(feature = "sqlserver")]
        NativeTreeTestCase {
            description: "nested batch",
            sql: "BEGIN SELECT 1; SELECT 2; END;",
            dialect: Dialect::SqlServer,
            expected_statements: 1,
            expected_gaps: &[],
            expected_nested: &["SELECT 1;", "SELECT 2;"],
            expected_path: false,
        },
    ];
    for test_case in test_cases {
        let sql = test_case.sql;
        let parsed = parse_native(sql, test_case.dialect).expect(test_case.description);
        let gaps: Vec<_> = parsed
            .gaps
            .iter()
            .map(|gap| (gap.construct, &sql[gap.start..gap.end]))
            .collect();
        let nested: Vec<_> = parsed
            .ranges
            .iter()
            .filter(|range| range.depth == 1)
            .map(|range| &sql[range.start..range.end])
            .collect();
        assert_eq!(
            parsed.statements.len(),
            test_case.expected_statements,
            "{}",
            test_case.description
        );
        assert_eq!(gaps, test_case.expected_gaps, "{}", test_case.description);
        assert_eq!(
            nested, test_case.expected_nested,
            "{}",
            test_case.description
        );
        assert_eq!(
            parsed.statements[0].contains(|node| matches!(node, Expression::JSONExtract(_))),
            test_case.expected_path,
            "{}",
            test_case.description
        );
    }
}
