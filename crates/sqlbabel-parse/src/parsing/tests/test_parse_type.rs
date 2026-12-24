//! Standalone data types: each dialect's own type spellings parse, and text after the type is refused.

use sqlbabel_syntax::Dialect;

use crate::parsing::main::parse_type::parse_type;
use crate::parsing::tests::helpers::{error_names, type_kind};
#[cfg(any(feature = "bigquery", feature = "clickhouse"))]
use crate::parsing::tests::test_types::NestedTypeTestCase;
use crate::parsing::tests::test_types::ParseTypeTestCase;

#[test]
fn given_a_type_written_in_a_dialect_when_parsed_alone_then_it_reads_as_that_dialect_spells_it() {
    let test_cases = [
        ParseTypeTestCase {
            description: "Snowflake NUMBER, kept as written until types are normalised",
            dialect: Dialect::Snowflake,
            text: "NUMBER(38, 0)",
            expected_type: Ok("Named"),
        },
        ParseTypeTestCase {
            description: "Snowflake semi-structured VARIANT",
            dialect: Dialect::Snowflake,
            text: "VARIANT",
            expected_type: Ok("Custom"),
        },
        #[cfg(feature = "bigquery")]
        ParseTypeTestCase {
            description: "BigQuery struct of an array",
            dialect: Dialect::BigQuery,
            text: "STRUCT<a INT64, b ARRAY<STRING>>",
            expected_type: Ok("Struct"),
        },
        ParseTypeTestCase {
            description: "DuckDB map",
            dialect: Dialect::DuckDB,
            text: "MAP(VARCHAR, INTEGER)",
            expected_type: Ok("Map"),
        },
        ParseTypeTestCase {
            description: "DuckDB list suffix",
            dialect: Dialect::DuckDB,
            text: "VARCHAR[]",
            expected_type: Ok("Array"),
        },
        #[cfg(feature = "databricks")]
        ParseTypeTestCase {
            description: "Databricks struct with colon fields inside an array",
            dialect: Dialect::Databricks,
            text: "ARRAY<STRUCT<a: INT, b: STRING>>",
            expected_type: Ok("Array"),
        },
        ParseTypeTestCase {
            description: "PostgreSQL multi-word timestamp",
            dialect: Dialect::PostgreSQL,
            text: "timestamp with time zone",
            expected_type: Ok("Timestamp"),
        },
        #[cfg(feature = "clickhouse")]
        ParseTypeTestCase {
            description: "ClickHouse nullable wrapper",
            dialect: Dialect::ClickHouse,
            text: "Nullable(String)",
            expected_type: Ok("Nullable"),
        },
        #[cfg(feature = "sqlserver")]
        ParseTypeTestCase {
            description: "SQL Server NVARCHAR(MAX)",
            dialect: Dialect::SqlServer,
            text: "NVARCHAR(MAX)",
            expected_type: Ok("Custom"),
        },
        ParseTypeTestCase {
            description: "a shared-parser type with one trailing semicolon",
            dialect: Dialect::DuckDB,
            text: "INTEGER;",
            expected_type: Ok("Int"),
        },
        #[cfg(feature = "postgres")]
        ParseTypeTestCase {
            description: "PostgreSQL's own grammar reads an internal type name",
            dialect: Dialect::PostgreSQL,
            text: "int4",
            expected_type: Ok("Int"),
        },
        #[cfg(feature = "bigquery")]
        ParseTypeTestCase {
            description: "a BigQuery field option a statement keeps only as text",
            dialect: Dialect::BigQuery,
            text: "STRUCT<a INT64 OPTIONS(description = @@`x`.`y`)>",
            expected_type: Err("quoted_system_variable_path"),
        },
        #[cfg(feature = "clickhouse")]
        ParseTypeTestCase {
            description: "a ClickHouse enum name with a short hex escape",
            dialect: Dialect::ClickHouse,
            text: "Enum8('\\x4' = 1)",
            expected_type: Err("a hex escape needs two hexadecimal digits"),
        },
        #[cfg(feature = "clickhouse")]
        ParseTypeTestCase {
            description: "a ClickHouse enum name spelling bytes that are not UTF-8",
            dialect: Dialect::ClickHouse,
            text: "Enum8('\\xFF' = 1)",
            expected_type: Err("non_utf8_literal"),
        },
        ParseTypeTestCase {
            description: "empty text, placed on the first line",
            dialect: Dialect::Snowflake,
            text: "",
            expected_type: Err("line 1, column 1"),
        },
        #[cfg(feature = "sqlite")]
        ParseTypeTestCase {
            description: "SQLite three words naming one type",
            dialect: Dialect::SQLite,
            text: "UNSIGNED BIG INT",
            expected_type: Ok("Custom"),
        },
        #[cfg(feature = "sqlite")]
        ParseTypeTestCase {
            description: "SQLite two words with a length",
            dialect: Dialect::SQLite,
            text: "VARYING CHARACTER(255)",
            expected_type: Ok("Custom"),
        },
        #[cfg(feature = "sqlite")]
        ParseTypeTestCase {
            description: "SQLite two words SQLite reads with real affinity",
            dialect: Dialect::SQLite,
            text: "FLOATING POINT",
            expected_type: Ok("Custom"),
        },
        #[cfg(feature = "sqlite")]
        ParseTypeTestCase {
            description: "SQLite comment-only text names no type",
            dialect: Dialect::SQLite,
            text: "-- none",
            expected_type: Err("incomplete input"),
        },
        #[cfg(feature = "sqlite")]
        ParseTypeTestCase {
            description: "SQLite text after the type",
            dialect: Dialect::SQLite,
            text: "INTEGER;",
            expected_type: Err("syntax error"),
        },
        #[cfg(feature = "sqlite")]
        ParseTypeTestCase {
            description: "SQLite text after a NUL character",
            dialect: Dialect::SQLite,
            text: "INT\0garbage",
            expected_type: Err("a NUL character ends the type text"),
        },
        #[cfg(feature = "sqlserver")]
        ParseTypeTestCase {
            description: "a SQL Server XML schema collection a statement keeps only as text",
            dialect: Dialect::SqlServer,
            text: "XML(CONTENT dbo.s)",
            expected_type: Err("the type uses xml_schema_collection"),
        },
        ParseTypeTestCase {
            description: "a word after the type",
            dialect: Dialect::DuckDB,
            text: "INTEGER extra",
            expected_type: Err("Unexpected token after data type"),
        },
        ParseTypeTestCase {
            description: "an unclosed precision",
            dialect: Dialect::Snowflake,
            text: "DECIMAL(10, 2",
            expected_type: Err("Expected"),
        },
        #[cfg(feature = "bigquery")]
        ParseTypeTestCase {
            description: "a BigQuery refusal located after a multi-byte name",
            dialect: Dialect::BigQuery,
            text: "STRUCT<`é` INT64> extra",
            expected_type: Err("line 1, column 19"),
        },
    ];
    for test_case in test_cases {
        let kind: Result<String, String> = parse_type(test_case.text, test_case.dialect)
            .map(|data_type| type_kind(&format!("{data_type:?}")))
            .map_err(|error| error.to_string());
        assert_eq!(
            kind.as_ref()
                .map(String::as_str)
                .map_err(|error| error_names(error, test_case.expected_type)),
            test_case.expected_type,
            "{}",
            test_case.description
        );
    }
}

#[cfg(any(feature = "bigquery", feature = "clickhouse"))]
#[test]
fn given_a_type_nested_as_deep_as_a_statement_allows_when_parsed_alone_then_the_same_limit_decides()
{
    let test_cases = [
        #[cfg(feature = "clickhouse")]
        NestedTypeTestCase {
            description: "a ClickHouse aggregate state within the statement depth limit",
            dialect: Dialect::ClickHouse,
            prefix: "AggregateFunction(sum(1",
            term: " + 1",
            count: 400,
            suffix: "), UInt64)",
            expected_type: Ok("ClickHouse"),
        },
        #[cfg(feature = "clickhouse")]
        NestedTypeTestCase {
            description: "a ClickHouse aggregate state past the statement depth limit",
            dialect: Dialect::ClickHouse,
            prefix: "AggregateFunction(sum(1",
            term: " + 1",
            count: 520,
            suffix: "), UInt64)",
            expected_type: Err("Maximum parse depth exceeded"),
        },
        #[cfg(feature = "bigquery")]
        NestedTypeTestCase {
            description: "a BigQuery field option past the statement depth limit",
            dialect: Dialect::BigQuery,
            prefix: "STRUCT<a INT64 OPTIONS(description = 1",
            term: " + 1",
            count: 9000,
            suffix: ")>",
            expected_type: Err("nests too deeply"),
        },
    ];
    for test_case in test_cases {
        let text: String = format!(
            "{}{}{}",
            test_case.prefix,
            test_case.term.repeat(test_case.count),
            test_case.suffix
        );
        let kind: Result<String, String> = parse_type(&text, test_case.dialect)
            .map(|data_type| type_kind(&format!("{data_type:?}")))
            .map_err(|error| error.to_string());
        assert_eq!(
            kind.as_ref()
                .map(String::as_str)
                .map_err(|error| error_names(error, test_case.expected_type)),
            test_case.expected_type,
            "{}",
            test_case.description
        );
    }
}
