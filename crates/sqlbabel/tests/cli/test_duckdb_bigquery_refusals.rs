//! DuckDB SQL that `sqlbabel convert --target bigquery` refuses, and the help each refusal prints.

use crate::helpers::run_beside_policy;
use crate::test_types::RefusalHelpTestCase;

#[test]
fn given_duckdb_sql_bigquery_refuses_when_converting_then_each_refusal_prints_its_own_help_or_none()
{
    let test_cases = [
        RefusalHelpTestCase {
            description: "DISTINCT ON whose order may tie rows is no type condition, so no cast help",
            sql: "WITH input AS (SELECT 1 AS g, 2 AS x) SELECT DISTINCT ON (g) g, x FROM input ORDER BY x + 1",
            expected_code: "error[SBL0002]",
            expected_helps: &[],
        },
        RefusalHelpTestCase {
            description: "DISTINCT ON a select-list position is no type condition either",
            sql: "WITH input AS (SELECT 1 AS g, 2 AS x) SELECT DISTINCT ON (1) g, x FROM input ORDER BY x",
            expected_code: "error[SBL0002]",
            expected_helps: &[],
        },
        RefusalHelpTestCase {
            description: "two results of one name take the alias help",
            sql: "WITH input AS (SELECT 1 AS a, 2 AS b) SELECT a AS r, b AS r FROM input",
            expected_code: "error[SBL0004]",
            expected_helps: &[
                "give each result column its own alias, such as `SELECT 1 AS first, 1 AS second`",
            ],
        },
        RefusalHelpTestCase {
            description: "DISTINCT over a DOUBLE stays a type condition, which a cast can settle",
            sql: "WITH input AS (SELECT CAST(1.5 AS DOUBLE) AS d) SELECT DISTINCT d FROM input",
            expected_code: "error[SBL0003]",
            expected_helps: &[
                "cast the values to the DuckDB types it supports; for a function, cast them to a type the label names, where that keeps the statement's meaning",
            ],
        },
    ];
    for test_case in test_cases {
        let (exit_code, _, stderr) = run_beside_policy(
            &["convert", "--dialect", "duckdb", "--target", "bigquery"],
            (None, test_case.sql),
        );
        let helps: Vec<&str> = stderr
            .lines()
            .filter_map(|line| line.trim_start().strip_prefix("= help: "))
            .collect();

        assert_eq!(exit_code, Some(1), "{}: {stderr}", test_case.description);
        assert!(
            stderr.contains(test_case.expected_code),
            "{}: {stderr}",
            test_case.description
        );
        assert_eq!(
            helps, test_case.expected_helps,
            "{}: {stderr}",
            test_case.description
        );
    }
}
