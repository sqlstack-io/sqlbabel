use crate::helpers::{convert_outcome, databricks_column, run_convert};
use crate::test_types::{ChainValueTestCase, ConvertTestCase};

#[test]
fn given_random_draws_without_a_seed_when_running_then_duckdb_draws_over_the_range_databricks_draws_from()
 {
    let test_cases = [
        ChainValueTestCase {
            description: "RAND and RANDOM are DOUBLEs in [0, 1), as recorded",
            sql: "SELECT typeof(rand()) || ' ' || typeof(random()) AS r",
            expected_value: r#"Text("double double")"#,
        },
        ChainValueTestCase {
            description: "RAND and RANDOM lie in [0, 1) on every row and differ between rows",
            sql: "SELECT min(least(rand(), random())) >= 0 AND max(greatest(rand(), random())) < 1 AND count(DISTINCT rand()) > 1990 AS r FROM explode(sequence(1, 2000)) AS t(i)",
            expected_value: "Boolean(true)",
        },
        ChainValueTestCase {
            description: "RANDN is never NULL, and about 68% of its draws lie within one of zero, half of them above it, as the standard normal distribution's do",
            sql: "SELECT count_if(x BETWEEN -1 AND 1) BETWEEN 1240 AND 1490 AND count_if(x > 0) BETWEEN 850 AND 1150 AND count(x) = 2000 AS r FROM (SELECT randn() AS x FROM explode(sequence(1, 2000)) AS t(i))",
            expected_value: "Boolean(true)",
        },
        ChainValueTestCase {
            description: "RANDSTR gives the requested length of letters and digits, as recorded, and RANDSTR(0) the empty string",
            sql: "SELECT bool_and(length(randstr(8)) = 8 AND randstr(8) RLIKE '^[A-Za-z0-9]{8}$') AND bool_and(randstr(0) = '') AS r FROM explode(sequence(1, 2000)) AS t(i)",
            expected_value: "Boolean(true)",
        },
        ChainValueTestCase {
            description: "UNIFORM of DOUBLE bounds is a DOUBLE between them, as recorded",
            sql: "SELECT typeof(uniform(0.5D, 1.5D)) AS r FROM explode(sequence(1, 2000)) AS t(i) GROUP BY ALL HAVING bool_and(uniform(0.5D, 1.5D) BETWEEN 0.5D AND 1.5D)",
            expected_value: r#"Text("double")"#,
        },
        ChainValueTestCase {
            description: "UNIFORM of INT bounds is an INT truncated toward zero, below the upper bound, for positive and negative bounds, as recorded",
            sql: "SELECT typeof(min(u)) || ' ' || min(u) || ' ' || max(u) || ' ' || min(v) || ' ' || max(v) AS r FROM (SELECT uniform(10, 20) AS u, uniform(-20, -10) AS v FROM explode(sequence(1, 2000)) AS t(i))",
            expected_value: r#"Text("int 10 19 -19 -10")"#,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            databricks_column(test_case.sql).as_deref(),
            Ok(test_case.expected_value),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_seeded_or_unknown_random_draw_when_converting_then_it_is_refused() {
    let test_cases = [
        ConvertTestCase {
            description: "RAND with a seed, which Databricks repeats on every row, is refused",
            sql: "SELECT rand(7) AS r",
            flags: &["--dialect", "databricks"],
            mention: "no rule converts RAND of (INT)",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "RANDSTR with a seed is refused",
            sql: "SELECT randstr(6, 7) AS r",
            flags: &["--dialect", "databricks"],
            mention: "no rule converts RANDSTR of (INT, INT)",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "UNIFORM with a seed is refused",
            sql: "SELECT uniform(1, 1000, 7) AS r",
            flags: &["--dialect", "databricks"],
            mention: "no rule converts UNIFORM of (INT, INT, INT)",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "UNIFORM of reversed INT bounds, which no recording shows, is refused",
            sql: "SELECT uniform(20, 10) AS r",
            flags: &["--dialect", "databricks"],
            mention: "no rule converts UNIFORM of (INT, INT)",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "UNIFORM of SMALLINT bounds, whose SMALLINT draws no recording shows, is refused",
            sql: "SELECT uniform(1S, 10S) AS r",
            flags: &["--dialect", "databricks"],
            mention: "no rule converts UNIFORM of (SMALLINT, SMALLINT)",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "UNIFORM of BIGINT bounds, whose BIGINT draws no recording shows, is refused",
            sql: "SELECT uniform(1L, 10L) AS r",
            flags: &["--dialect", "databricks"],
            mention: "no rule converts UNIFORM of (BIGINT, BIGINT)",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "UNIFORM of a column bound, which Databricks rejects as no constant, is refused",
            sql: "SELECT uniform(i, 10) AS r FROM explode(sequence(1, 3)) AS t(i)",
            flags: &["--dialect", "databricks"],
            mention: "no rule converts UNIFORM of (INT, INT)",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "UNIFORM of DECIMAL bounds, which Databricks rounds to the DECIMAL type, is refused",
            sql: "SELECT uniform(0.5, 1.5) AS r",
            flags: &["--dialect", "databricks"],
            mention: "no rule converts UNIFORM of (DECIMAL(1,1), DECIMAL(2,1))",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "--strict refuses an unseeded draw, which returns other values than Databricks",
            sql: "SELECT rand() AS r",
            flags: &["--dialect", "databricks", "--strict"],
            mention: "random_draws",
            expected_outcome: convert_outcome(1, false),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            run_convert(test_case.sql, test_case.flags, test_case.mention),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}
