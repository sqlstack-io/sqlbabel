//! Each engine's own answer for every keyword it was asked about, against `reserves_name`.

use serde_json::Value;
use sqlbabel_syntax::Dialect;

use crate::naming::main::reserves_name::reserves_name;
use crate::naming::tests::helpers::words;
use crate::naming::tests::test_types::EngineFixtureTestCase;

#[test]
fn given_every_keyword_an_engine_was_asked_about_when_judging_it_as_a_name_then_the_engine_agrees()
{
    let test_cases = [
        #[cfg(feature = "duckdb")]
        EngineFixtureTestCase {
            description: "DuckDB refuses reserved and function or type keywords, unless also a column name keyword",
            dialect: Dialect::DuckDB,
            fixture: include_str!("fixtures/duckdb.json"),
            expected_refused: 105,
        },
        #[cfg(feature = "postgres")]
        EngineFixtureTestCase {
            description: "PostgreSQL refuses reserved and function-or-type keywords",
            dialect: Dialect::PostgreSQL,
            fixture: include_str!("fixtures/postgres.json"),
            expected_refused: 101,
        },
        #[cfg(feature = "sqlite")]
        EngineFixtureTestCase {
            description: "SQLite refuses keywords without a name fallback, but not its join words, and IF",
            dialect: Dialect::SQLite,
            fixture: include_str!("fixtures/sqlite.json"),
            expected_refused: 59,
        },
        #[cfg(feature = "bigquery")]
        EngineFixtureTestCase {
            description: "BigQuery refuses reserved keywords and its table operators",
            dialect: Dialect::BigQuery,
            fixture: include_str!("fixtures/bigquery.json"),
            expected_refused: 98,
        },
        #[cfg(feature = "sqlserver")]
        EngineFixtureTestCase {
            description: "SQL Server refuses reserved keywords",
            dialect: Dialect::SqlServer,
            fixture: include_str!("fixtures/sqlserver.json"),
            expected_refused: 179,
        },
        EngineFixtureTestCase {
            description: "Snowflake refuses reserved keywords but WINDOW, and its join words",
            dialect: Dialect::Snowflake,
            fixture: include_str!("fixtures/snowflake.json"),
            expected_refused: 71,
        },
        EngineFixtureTestCase {
            description: "ClickHouse takes every keyword as a name",
            dialect: Dialect::ClickHouse,
            fixture: include_str!("fixtures/clickhouse.json"),
            expected_refused: 0,
        },
        EngineFixtureTestCase {
            description: "Databricks takes every keyword as a name",
            dialect: Dialect::Databricks,
            fixture: include_str!("fixtures/databricks.json"),
            expected_refused: 0,
        },
    ];
    for test_case in test_cases {
        let fixture: Value = serde_json::from_str(test_case.fixture).expect("fixture JSON");
        let refused: Vec<&str> = words(&fixture, "refused");
        let mut probed: Vec<&str> = refused
            .iter()
            .copied()
            .chain(words(&fixture, "accepted"))
            .collect();
        probed.sort_unstable();
        let flagged = |spell: fn(&str) -> String| -> Vec<&str> {
            probed
                .iter()
                .copied()
                .filter(|word| reserves_name(&spell(word), test_case.dialect) == Some(true))
                .collect()
        };
        assert_eq!(
            refused.len(),
            test_case.expected_refused,
            "{}",
            test_case.description
        );
        assert_eq!(
            flagged(str::to_owned),
            refused,
            "{}: upper case",
            test_case.description
        );
        assert_eq!(
            flagged(str::to_ascii_lowercase),
            refused,
            "{}: lower case",
            test_case.description
        );
        let refused_after_schema_only: Vec<&str> = words(&fixture, "refused_qualified")
            .into_iter()
            .filter(|word| !refused.contains(word))
            .collect();
        assert!(
            refused_after_schema_only.is_empty(),
            "{}: quoting each flagged part misses {refused_after_schema_only:?}",
            test_case.description
        );
    }
}
