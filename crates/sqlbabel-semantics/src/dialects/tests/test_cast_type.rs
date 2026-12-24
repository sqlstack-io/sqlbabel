//! Cast targets: each dialect spells the type a cast produces as its engine names it.

use sqlbabel_parse::parsing::main::parse_type::parse_type;

use crate::dialects::constants::{
    BIGQUERY, CLICKHOUSE, DATABRICKS, DUCKDB, POSTGRES, SNOWFLAKE, SQL_SERVER, SQLITE,
};
use crate::dialects::main::cast_type::cast_type;
use crate::dialects::tests::test_types::CastTypeTestCase;

#[test]
fn given_a_cast_target_when_typed_by_its_dialect_then_the_engine_spelling_names_its_family() {
    let test_cases = [
        CastTypeTestCase {
            description: "ClickHouse resolves the BIGINT alias to Int64",
            profile: &CLICKHOUSE,
            text: "BIGINT",
            expected_type: Some("Int64"),
        },
        CastTypeTestCase {
            description: "ClickHouse INT",
            profile: &CLICKHOUSE,
            text: "INT",
            expected_type: Some("Int32"),
        },
        CastTypeTestCase {
            description: "ClickHouse VARCHAR(10)",
            profile: &CLICKHOUSE,
            text: "VARCHAR(10)",
            expected_type: Some("String"),
        },
        CastTypeTestCase {
            description: "ClickHouse TEXT",
            profile: &CLICKHOUSE,
            text: "TEXT",
            expected_type: Some("String"),
        },
        CastTypeTestCase {
            description: "ClickHouse DECIMAL(10, 2)",
            profile: &CLICKHOUSE,
            text: "DECIMAL(10, 2)",
            expected_type: Some("Decimal(10, 2)"),
        },
        CastTypeTestCase {
            description: "ClickHouse DECIMAL",
            profile: &CLICKHOUSE,
            text: "DECIMAL",
            expected_type: Some("Decimal(10, 0)"),
        },
        CastTypeTestCase {
            description: "ClickHouse DOUBLE",
            profile: &CLICKHOUSE,
            text: "DOUBLE",
            expected_type: Some("Float64"),
        },
        CastTypeTestCase {
            description: "ClickHouse REAL",
            profile: &CLICKHOUSE,
            text: "REAL",
            expected_type: Some("Float32"),
        },
        CastTypeTestCase {
            description: "ClickHouse DATE",
            profile: &CLICKHOUSE,
            text: "DATE",
            expected_type: Some("Date"),
        },
        CastTypeTestCase {
            description: "ClickHouse TIMESTAMP",
            profile: &CLICKHOUSE,
            text: "TIMESTAMP",
            expected_type: Some("DateTime"),
        },
        CastTypeTestCase {
            description: "ClickHouse DATETIME",
            profile: &CLICKHOUSE,
            text: "DATETIME",
            expected_type: Some("DateTime"),
        },
        CastTypeTestCase {
            description: "ClickHouse BOOL",
            profile: &CLICKHOUSE,
            text: "BOOL",
            expected_type: Some("Bool"),
        },
        CastTypeTestCase {
            description: "ClickHouse TINYINT",
            profile: &CLICKHOUSE,
            text: "TINYINT",
            expected_type: Some("Int8"),
        },
        CastTypeTestCase {
            description: "ClickHouse Nullable(Int32)",
            profile: &CLICKHOUSE,
            text: "Nullable(Int32)",
            expected_type: Some("Nullable(Int32)"),
        },
        CastTypeTestCase {
            description: "ClickHouse LowCardinality(String)",
            profile: &CLICKHOUSE,
            text: "LowCardinality(String)",
            expected_type: Some("LowCardinality(String)"),
        },
        CastTypeTestCase {
            description: "Snowflake NUMBER(10,2)",
            profile: &SNOWFLAKE,
            text: "NUMBER(10,2)",
            expected_type: Some("NUMBER(10,2)"),
        },
        CastTypeTestCase {
            description: "Snowflake TIMESTAMP_NTZ",
            profile: &SNOWFLAKE,
            text: "TIMESTAMP_NTZ",
            expected_type: Some("TIMESTAMPNTZ"),
        },
        CastTypeTestCase {
            description: "Snowflake VARIANT",
            profile: &SNOWFLAKE,
            text: "VARIANT",
            expected_type: Some("VARIANT"),
        },
        CastTypeTestCase {
            description: "DuckDB HUGEINT",
            profile: &DUCKDB,
            text: "HUGEINT",
            expected_type: Some("HUGEINT"),
        },
        CastTypeTestCase {
            description: "DuckDB TIMESTAMPTZ",
            profile: &DUCKDB,
            text: "TIMESTAMPTZ",
            expected_type: Some("TIMESTAMPTZ"),
        },
        CastTypeTestCase {
            description: "PostgreSQL int4",
            profile: &POSTGRES,
            text: "int4",
            expected_type: Some("INT"),
        },
        CastTypeTestCase {
            description: "PostgreSQL timestamptz",
            profile: &POSTGRES,
            text: "timestamptz",
            expected_type: Some("TIMESTAMPTZ"),
        },
        CastTypeTestCase {
            description: "BigQuery INT",
            profile: &BIGQUERY,
            text: "INT",
            expected_type: Some("INT64"),
        },
        CastTypeTestCase {
            description: "BigQuery NUMERIC(10, 2)",
            profile: &BIGQUERY,
            text: "NUMERIC(10, 2)",
            expected_type: Some("NUMERIC(10,2)"),
        },
        CastTypeTestCase {
            description: "Databricks STRING",
            profile: &DATABRICKS,
            text: "STRING",
            expected_type: Some("STRING"),
        },
        CastTypeTestCase {
            description: "Databricks TIMESTAMP_NTZ",
            profile: &DATABRICKS,
            text: "TIMESTAMP_NTZ",
            expected_type: Some("TIMESTAMP_NTZ"),
        },
        CastTypeTestCase {
            description: "SQLite reads UNSIGNED BIG INT with integer affinity",
            profile: &SQLITE,
            text: "UNSIGNED BIG INT",
            expected_type: Some("INTEGER"),
        },
        CastTypeTestCase {
            description: "SQLite VARYING CHARACTER(255)",
            profile: &SQLITE,
            text: "VARYING CHARACTER(255)",
            expected_type: Some("TEXT"),
        },
        CastTypeTestCase {
            description: "SQLite gives FLOATING POINT integer affinity, as its name contains INT",
            profile: &SQLITE,
            text: "FLOATING POINT",
            expected_type: Some("INTEGER"),
        },
        CastTypeTestCase {
            description: "SQLite has no date type, so a DATE cast is left untyped",
            profile: &SQLITE,
            text: "DATE",
            expected_type: None,
        },
        CastTypeTestCase {
            description: "SQL Server NVARCHAR(MAX)",
            profile: &SQL_SERVER,
            text: "NVARCHAR(MAX)",
            expected_type: Some("NVARCHAR(MAX)"),
        },
        CastTypeTestCase {
            description: "SQL Server DATETIME2",
            profile: &SQL_SERVER,
            text: "DATETIME2",
            expected_type: Some("DATETIME2"),
        },
        CastTypeTestCase {
            description: "SQL Server FLOAT",
            profile: &SQL_SERVER,
            text: "FLOAT",
            expected_type: Some("FLOAT"),
        },
        CastTypeTestCase {
            description: "SQLite gives CHAR(10) text affinity",
            profile: &SQLITE,
            text: "CHAR(10)",
            expected_type: Some("TEXT"),
        },
        CastTypeTestCase {
            description: "SQLite gives a bare CHARACTER text affinity",
            profile: &SQLITE,
            text: "CHARACTER",
            expected_type: Some("TEXT"),
        },
        CastTypeTestCase {
            description: "SQLite keeps BLOB as a blob",
            profile: &SQLITE,
            text: "BLOB",
            expected_type: Some("BLOB"),
        },
        CastTypeTestCase {
            description: "SQLite gives TINYINT integer affinity",
            profile: &SQLITE,
            text: "TINYINT",
            expected_type: Some("INTEGER"),
        },
        CastTypeTestCase {
            description: "SQLite gives SMALLINT integer affinity",
            profile: &SQLITE,
            text: "SMALLINT",
            expected_type: Some("INTEGER"),
        },
        CastTypeTestCase {
            description: "SQL Server SMALLINT",
            profile: &SQL_SERVER,
            text: "SMALLINT",
            expected_type: Some("SMALLINT"),
        },
        CastTypeTestCase {
            description: "SQL Server TINYINT",
            profile: &SQL_SERVER,
            text: "TINYINT",
            expected_type: Some("TINYINT"),
        },
        CastTypeTestCase {
            description: "SQL Server gives a BINARY cast without a length 30 bytes",
            profile: &SQL_SERVER,
            text: "BINARY",
            expected_type: Some("BINARY(30)"),
        },
        CastTypeTestCase {
            description: "SQL Server VARBINARY(10)",
            profile: &SQL_SERVER,
            text: "VARBINARY(10)",
            expected_type: Some("VARBINARY(10)"),
        },
        CastTypeTestCase {
            description: "Snowflake SMALLINT",
            profile: &SNOWFLAKE,
            text: "SMALLINT",
            expected_type: Some("SMALLINT"),
        },
        CastTypeTestCase {
            description: "Snowflake TINYINT",
            profile: &SNOWFLAKE,
            text: "TINYINT",
            expected_type: Some("TINYINT"),
        },
        CastTypeTestCase {
            description: "Snowflake CHAR(10)",
            profile: &SNOWFLAKE,
            text: "CHAR(10)",
            expected_type: Some("CHAR(10)"),
        },
        CastTypeTestCase {
            description: "Snowflake BINARY",
            profile: &SNOWFLAKE,
            text: "BINARY",
            expected_type: Some("BINARY"),
        },
    ];
    for test_case in test_cases {
        let spelled: Option<String> = parse_type(test_case.text, test_case.profile.dialect())
            .ok()
            .and_then(|data_type| cast_type(test_case.profile, &data_type));
        assert_eq!(
            spelled.as_deref(),
            test_case.expected_type,
            "{}",
            test_case.description
        );
    }
}
