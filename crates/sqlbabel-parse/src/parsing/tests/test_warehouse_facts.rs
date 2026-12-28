//! Warehouse inputs as read by a project model reader.

use crate::parsing::tests::test_types::WarehouseTestCase;
use crate::{adapter_dialect, parse_native, plain_relation_name, row_generators};

#[test]
fn given_a_model_when_read_by_adapter_then_only_known_relation_shapes_generate_rows() {
    let test_cases = [
        WarehouseTestCase {
            description: "Snowflake generator with a named argument",
            adapter: "snowflake",
            sql: "SELECT * FROM TABLE(GENERATOR(ROWCOUNT => 3)) g",
            expected_generators: Some(1),
            expected_plain: false,
        },
        WarehouseTestCase {
            description: "quoted wrapper is a user call",
            adapter: "snowflake",
            sql: "SELECT * FROM \"TABLE\"(GENERATOR(ROWCOUNT => 3)) g",
            expected_generators: Some(0),
            expected_plain: false,
        },
        WarehouseTestCase {
            description: "quoted generator",
            adapter: "snowflake",
            sql: "SELECT * FROM TABLE(\"GENERATOR\"(ROWCOUNT => 3)) g",
            expected_generators: Some(0),
            expected_plain: false,
        },
        WarehouseTestCase {
            description: "unrecognized generator option",
            adapter: "snowflake",
            sql: "SELECT * FROM TABLE(GENERATOR(size => 3)) g",
            expected_generators: Some(0),
            expected_plain: false,
        },
        WarehouseTestCase {
            description: "an opaque command makes even a partial list unsafe",
            adapter: "snowflake",
            sql: "GET @stage file:///tmp/; SELECT * FROM TABLE(GENERATOR(ROWCOUNT => 3))",
            expected_generators: None,
            expected_plain: false,
        },
        #[cfg(feature = "duckdb")]
        WarehouseTestCase {
            description: "two inputs, not the projection or the qualified call",
            adapter: "duckdb",
            sql: "SELECT range(4) FROM range(2) t(i) CROSS JOIN generate_series(1,3) s(j) CROSS JOIN app.range(3)",
            expected_generators: Some(2),
            expected_plain: true,
        },
        #[cfg(feature = "postgres")]
        WarehouseTestCase {
            description: "only the two-argument series, not the one-argument overload",
            adapter: "postgres",
            sql: "SELECT * FROM generate_series(1, 4) AS s(i), generate_series(4) t",
            expected_generators: Some(1),
            expected_plain: false,
        },
        #[cfg(feature = "databricks")]
        WarehouseTestCase {
            description: "range and exploded sequence, not an ordinary array",
            adapter: "databricks",
            sql: "SELECT * FROM range(4) a CROSS JOIN explode(sequence(1, 4)) b CROSS JOIN explode(items) c",
            expected_generators: Some(2),
            expected_plain: true,
        },
        #[cfg(feature = "bigquery")]
        WarehouseTestCase {
            description: "unnested array generator, not a quoted function",
            adapter: "bigquery",
            sql: "SELECT * FROM UNNEST(GENERATE_ARRAY(1, 4)) n, UNNEST(`GENERATE_ARRAY`(1,4)) m",
            expected_generators: Some(1),
            expected_plain: true,
        },
        #[cfg(feature = "sqlite")]
        WarehouseTestCase {
            description: "SQLite does not borrow a DuckDB function",
            adapter: "sqlite",
            sql: "SELECT * FROM range(3)",
            expected_generators: Some(0),
            expected_plain: true,
        },
        #[cfg(feature = "clickhouse")]
        WarehouseTestCase {
            description: "ClickHouse scalar array",
            adapter: "clickhouse",
            sql: "SELECT range(3) FROM orders PREWHERE id > 0",
            expected_generators: Some(0),
            expected_plain: true,
        },
        #[cfg(feature = "sqlserver")]
        WarehouseTestCase {
            description: "SQL Server bracketed table name",
            adapter: "sqlserver",
            sql: "SELECT TOP (2) * FROM [range]",
            expected_generators: Some(0),
            expected_plain: true,
        },
    ];
    for test_case in test_cases {
        let dialect = adapter_dialect(test_case.adapter).expect(test_case.description);
        let parsed = parse_native(test_case.sql, dialect).expect(test_case.description);
        assert_eq!(
            row_generators(&parsed, dialect).map(|items| items.len()),
            test_case.expected_generators,
            "{}",
            test_case.description
        );
        assert_eq!(
            plain_relation_name("Order_Items2", dialect),
            Some(test_case.expected_plain),
            "{}",
            test_case.description
        );
        assert_eq!(
            plain_relation_name("2orders", dialect),
            Some(false),
            "{}",
            test_case.description
        );
    }
}
