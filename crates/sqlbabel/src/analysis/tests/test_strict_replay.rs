use sqlbabel_policy::policy::models::EvidenceDialect;

use crate::analysis::tests::helpers::{strict_changes, strict_cli, strict_snowflake};
use crate::analysis::tests::test_types::StrictReplayTestCase;
use crate::cli::models::{SourceDialect, TargetDialect};

#[test]
fn given_replay_cases_when_converting_in_strict_mode_then_each_outcome_matches_its_baseline() {
    let test_cases = [
        StrictReplayTestCase {
            description: "Snowflake",
            dialect: EvidenceDialect::Snowflake,
            policy_file: "policy.toml",
            convert: strict_snowflake,
            expected_changes: &[],
        },
        StrictReplayTestCase {
            description: "BigQuery",
            dialect: EvidenceDialect::Bigquery,
            policy_file: "policy-bigquery.toml",
            convert: |case, _| strict_cli(case, SourceDialect::Bigquery, TargetDialect::Duckdb),
            expected_changes: &[],
        },
        StrictReplayTestCase {
            description: "DuckDB",
            dialect: EvidenceDialect::Duckdb,
            policy_file: "policy-duckdb.toml",
            convert: |case, _| strict_cli(case, SourceDialect::Duckdb, TargetDialect::Bigquery),
            expected_changes: &[],
        },
        StrictReplayTestCase {
            description: "Databricks",
            dialect: EvidenceDialect::Databricks,
            policy_file: "policy-databricks.toml",
            convert: |case, _| strict_cli(case, SourceDialect::Databricks, TargetDialect::Duckdb),
            expected_changes: &[],
        },
        StrictReplayTestCase {
            description: "PostgreSQL",
            dialect: EvidenceDialect::Postgres,
            policy_file: "policy-postgres.toml",
            convert: |case, _| strict_cli(case, SourceDialect::Postgres, TargetDialect::Duckdb),
            expected_changes: &[],
        },
        StrictReplayTestCase {
            description: "SQLite",
            dialect: EvidenceDialect::Sqlite,
            policy_file: "policy-sqlite.toml",
            convert: |case, _| strict_cli(case, SourceDialect::Sqlite, TargetDialect::Duckdb),
            expected_changes: &[],
        },
        StrictReplayTestCase {
            description: "ClickHouse",
            dialect: EvidenceDialect::ClickHouse,
            policy_file: "policy-clickhouse.toml",
            convert: |case, _| strict_cli(case, SourceDialect::Clickhouse, TargetDialect::Duckdb),
            expected_changes: &[],
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            strict_changes(&test_case),
            test_case.expected_changes,
            "{}: review target/strict-{}.json against coverage/strict/{}.json",
            test_case.description,
            test_case.dialect.name(),
            test_case.dialect.name()
        );
    }
}
