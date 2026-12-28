//! Identifier spelling and lookup are independent of optional parser features.

use crate::naming::tests::test_types::IdentifierTestCase;
use crate::{
    Dialect, quote_identifier, resolved_column_name, resolved_relation_name, same_column_name,
    same_relation_name,
};

#[test]
fn given_decoded_identifiers_when_quoting_and_resolving_then_spelling_and_lookup_follow_the_dialect()
 {
    let test_cases = [
        // https://docs.snowflake.com/en/sql-reference/identifiers-syntax
        IdentifierTestCase {
            description: "Snowflake default quoted case",
            dialect: Dialect::Snowflake,
            expected_sql: r#""A""`\]b""#,
            expected_table: ["MIX", "MiX"],
            expected_column: ["MIX", "MiX"],
            expected_same_table: Some(false),
            expected_same_column: Some(false),
        },
        // https://www.postgresql.org/docs/18/sql-syntax-lexical.html#SQL-SYNTAX-IDENTIFIERS
        IdentifierTestCase {
            description: "PostgreSQL folds only bare names",
            dialect: Dialect::PostgreSQL,
            expected_sql: r#""A""`\]b""#,
            expected_table: ["mix", "MiX"],
            expected_column: ["mix", "MiX"],
            expected_same_table: Some(false),
            expected_same_column: Some(false),
        },
        // https://duckdb.org/docs/2.0/sql/dialect/keywords_and_identifiers.html
        IdentifierTestCase {
            description: "DuckDB preserves spelling even for case-insensitive names",
            dialect: Dialect::DuckDB,
            expected_sql: r#""A""`\]b""#,
            expected_table: ["MiX", "MiX"],
            expected_column: ["MiX", "MiX"],
            expected_same_table: Some(true),
            expected_same_column: Some(true),
        },
        // SQLite 3.53.1: CREATE TABLE "MiX" ("Col""Name" TEXT); SELECT "col""name" FROM mix;
        IdentifierTestCase {
            description: "SQLite keeps declared case in schema and result metadata",
            dialect: Dialect::SQLite,
            expected_sql: r#""A""`\]b""#,
            expected_table: ["MiX", "MiX"],
            expected_column: ["MiX", "MiX"],
            expected_same_table: Some(true),
            expected_same_column: Some(true),
        },
        // https://cloud.google.com/bigquery/docs/reference/standard-sql/lexical
        IdentifierTestCase {
            description: "BigQuery default dataset distinguishes tables but not columns",
            dialect: Dialect::BigQuery,
            expected_sql: r#"`A"\`\\]b`"#,
            expected_table: ["MiX", "MiX"],
            expected_column: ["MiX", "MiX"],
            expected_same_table: Some(false),
            expected_same_column: Some(true),
        },
        // https://docs.databricks.com/aws/en/sql/language-manual/sql-ref-identifiers
        // https://docs.databricks.com/aws/en/data-governance/unity-catalog/requirements
        IdentifierTestCase {
            description: "Databricks Unity Catalog stores lowercase tables and preserves columns",
            dialect: Dialect::Databricks,
            expected_sql: r#"`A"``\]b`"#,
            expected_table: ["mix", "mix"],
            expected_column: ["MiX", "MiX"],
            expected_same_table: Some(true),
            expected_same_column: Some(true),
        },
        // https://clickhouse.com/docs/sql-reference/syntax and ClickHouse 26.8.1.1107:
        // WITH MiX AS (SELECT 1 AS CoL) SELECT CoL FROM MiX; changing either reference fails.
        IdentifierTestCase {
            description: "ClickHouse distinguishes both names",
            dialect: Dialect::ClickHouse,
            expected_sql: r#"`A"\`\\]b`"#,
            expected_table: ["MiX", "MiX"],
            expected_column: ["MiX", "MiX"],
            expected_same_table: Some(false),
            expected_same_column: Some(false),
        },
        // https://learn.microsoft.com/en-us/sql/relational-databases/databases/database-identifiers
        IdentifierTestCase {
            description: "SQL Server requires a collation to decide case equivalence",
            dialect: Dialect::SqlServer,
            expected_sql: r#"[A"`\]]b]"#,
            expected_table: ["MiX", "MiX"],
            expected_column: ["MiX", "MiX"],
            expected_same_table: None,
            expected_same_column: None,
        },
    ];
    for test_case in test_cases {
        let dialect = test_case.dialect;
        assert_eq!(
            quote_identifier(r#"A"`\]b"#, dialect),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
        assert_eq!(
            [false, true].map(|quoted| resolved_relation_name("MiX", quoted, dialect)),
            test_case.expected_table,
            "{}",
            test_case.description
        );
        assert_eq!(
            [false, true].map(|quoted| resolved_column_name("MiX", quoted, dialect)),
            test_case.expected_column,
            "{}",
            test_case.description
        );
        assert_eq!(
            same_relation_name("MiX", "mix", dialect),
            test_case.expected_same_table,
            "{}",
            test_case.description
        );
        assert_eq!(
            same_column_name("MiX", "mix", dialect),
            test_case.expected_same_column,
            "{}",
            test_case.description
        );
        assert_eq!(
            same_relation_name("MiX", "MiX", dialect),
            Some(true),
            "{}",
            test_case.description
        );
        assert_eq!(
            same_column_name("MiX", "MiX", dialect),
            Some(true),
            "{}",
            test_case.description
        );
        assert_ne!(
            same_relation_name("orders", "items", dialect),
            Some(true),
            "{}",
            test_case.description
        );
        assert_ne!(
            same_column_name("id", "code", dialect),
            Some(true),
            "{}",
            test_case.description
        );
    }
}
