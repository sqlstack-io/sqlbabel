//! BigQuery conversions in both directions, with the DuckDB side run in a fresh session.

use crate::helpers::{aggregate_choice_report, bigquery_column, reported_column};
use crate::test_types::{AggregateChoiceTestCase, ChainValueTestCase};

#[test]
fn given_aggregate_choices_when_combining_policy_and_flags_then_only_effective_choices_change_sql()
{
    let lists = &[
        "List([BigInt(1), BigInt(3)])",
        "List([BigInt(3), BigInt(1)])",
    ];
    let strings = &[r#"Text("a|b")"#, r#"Text("b|a")"#];
    let test_cases = [
        AggregateChoiceTestCase {
            description: "BigQuery array aggregation retains the tie guard unless allowed",
            choice: "array_agg_any_order",
            expression: "ARRAY_AGG(i)",
            expected_sql: r#"ELSE coalesce(list("i"), []) END"#,
            expected_guard: Some("array_agg_order:"),
            expected_values: lists,
        },
        AggregateChoiceTestCase {
            description: "BigQuery string aggregation retains the tie guard unless allowed",
            choice: "listagg_any_order",
            expression: "STRING_AGG(g, '|')",
            expected_sql: r#"SELECT string_agg("g", '|')"#,
            expected_guard: Some("listagg_order:"),
            expected_values: strings,
        },
        AggregateChoiceTestCase {
            description: "BigQuery approximate counts need permission to count exactly",
            choice: "estimate",
            expression: "APPROX_COUNT_DISTINCT(i)",
            expected_sql: r#"SELECT count(DISTINCT "i")"#,
            expected_guard: None,
            expected_values: &["BigInt(2)"],
        },
        AggregateChoiceTestCase {
            description: "BigQuery floating sums can drop the order guard",
            choice: "float_sum_any_order",
            expression: "SUM(d)",
            expected_sql: r#"SELECT SUM("d")"#,
            expected_guard: Some("float_sum_order"),
            expected_values: &["Double(4.0)"],
        },
    ];
    for test_case in test_cases {
        let source = format!(
            "WITH input AS (SELECT 1 AS i, CAST(1.5 AS FLOAT64) AS d, CAST('a' AS STRING) AS g UNION ALL SELECT 3, 2.5, 'b') SELECT {} AS r FROM input",
            test_case.expression
        );
        let report = aggregate_choice_report(
            &test_case,
            &source,
            &["--dialect", "bigquery"],
            &["list_any_order", "uncompensated_sum", "statistic_rounding"],
        );
        let sql = report["sql"].as_str().expect("allowed translation");
        assert!(
            sql.contains(test_case.expected_sql),
            "{}: {sql}",
            test_case.description
        );
        let value = reported_column(&report).expect(test_case.description);
        assert!(
            test_case.expected_values.contains(&value.as_str()),
            "{}: {value}",
            test_case.description
        );
    }
}

#[test]
fn given_duckdb_aggregate_choices_when_allowed_then_sql_matches_the_query_run_on_bigquery() {
    let strings = &[r#"Text("a|b")"#, r#"Text("b|a")"#];
    let test_cases = [
        AggregateChoiceTestCase {
            description: "DuckDB array aggregation allows either permutation",
            choice: "array_agg_any_order",
            expression: "array_agg(i) AS r FROM input",
            expected_sql: "IFNULL(ARRAY_AGG(i), ERROR('BigQuery returns a NULL array as an empty one, so a NULL list cannot be returned')) AS r FROM input",
            expected_guard: None,
            expected_values: &["List([Int(1), Int(3)])", "List([Int(3), Int(1)])"],
        },
        AggregateChoiceTestCase {
            description: "DuckDB string aggregation preserves the separator",
            choice: "listagg_any_order",
            expression: "string_agg(g, '|') AS r FROM input",
            expected_sql: "STRING_AGG(g, '|') AS r FROM input",
            expected_guard: None,
            expected_values: strings,
        },
        AggregateChoiceTestCase {
            description: "DuckDB distinct lists can change order but must drop duplicates",
            choice: "list_any_order",
            expression: "list_distinct([i, 1, i]) AS r FROM input WHERE i = 3",
            expected_sql: "ARRAY(SELECT DISTINCT e FROM UNNEST([i, 1, i]) AS e WHERE e IS NOT NULL) AS r FROM input WHERE i = 3",
            expected_guard: None,
            expected_values: &["List([Int(1), Int(3)])", "List([Int(3), Int(1)])"],
        },
        AggregateChoiceTestCase {
            description: "DuckDB floating sums can drop the order guard",
            choice: "float_sum_any_order",
            expression: "sum(d) AS r FROM input",
            expected_sql: "SUM(d) AS r FROM input",
            expected_guard: Some("float_sum_order:"),
            expected_values: &["Double(4.0)"],
        },
        AggregateChoiceTestCase {
            description: "DuckDB compensated sums need their own permission",
            choice: "uncompensated_sum",
            expression: "fsum(d) AS r FROM input",
            expected_sql: "SUM(d) AS r FROM input",
            expected_guard: None,
            expected_values: &["Double(4.0)"],
        },
        AggregateChoiceTestCase {
            description: "DuckDB standard error uses population deviation",
            choice: "statistic_rounding",
            expression: "sem(d) AS r FROM input",
            expected_sql: "SAFE_DIVIDE(STDDEV_POP(d), SQRT(COUNT(d))) AS r FROM input",
            expected_guard: None,
            expected_values: &["Double(0.35355339059327373)"],
        },
    ];
    for test_case in test_cases {
        let source = format!(
            "WITH input AS (SELECT 1 AS i, CAST(1.5 AS DOUBLE) AS d, CAST('a' AS VARCHAR) AS g UNION ALL SELECT 3, CAST(2.5 AS DOUBLE), CAST('b' AS VARCHAR)) SELECT {}",
            test_case.expression
        );
        let report = aggregate_choice_report(
            &test_case,
            &source,
            &["--dialect", "duckdb", "--target", "bigquery"],
            &["estimate"],
        );
        let expected = format!(
            "WITH input AS (SELECT * FROM UNNEST([STRUCT(1 AS i, 1.5 AS d, 'a' AS g), STRUCT(3, 2.5, 'b')])) SELECT {}",
            test_case.expected_sql
        );
        assert_eq!(report["sql"], expected, "{}", test_case.description);
        let value =
            reported_column(&serde_json::json!({"sql": source})).expect(test_case.description);
        assert!(
            test_case.expected_values.contains(&value.as_str()),
            "{}: {value}",
            test_case.description
        );
    }
}

#[test]
fn given_an_error_branch_when_selected_then_the_message_matches_bigquery_verbatim() {
    let test_cases = [
        ChainValueTestCase {
            description: "the BigQuery job error preserves both spaces between a and b",
            sql: "SELECT IF(FALSE, 'ok', ERROR('a  b')) AS r",
            expected_value: "Invalid Input Error: raised by the query: a  b",
        },
        ChainValueTestCase {
            description: "a computed message retains its trailing space",
            sql: "SELECT IF(FALSE, 'ok', ERROR(CONCAT('bad: ', ''))) AS r",
            expected_value: "Invalid Input Error: raised by the query: bad: ",
        },
        ChainValueTestCase {
            description: "a NULL message raises the source error instead of returning NULL",
            sql: "SELECT IF(TRUE, ERROR(NULL), 1) AS r",
            expected_value: "Invalid Input Error: raised by the query: Input to ERROR function must not be NULL",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            bigquery_column(test_case.sql).expect_err(test_case.description),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_empty_json_objects_when_pruned_then_arrays_keep_their_positions() {
    let test_cases = [
        ChainValueTestCase {
            description: "pruning cascades to the root, yielding JSON null rather than SQL NULL",
            sql: r#"SELECT JSON_TYPE(JSON_STRIP_NULLS(JSON '{"a":{"b":{"c":null}}}', include_arrays => FALSE, remove_empty => TRUE)) AS r"#,
            expected_value: r#"Text("null")"#,
        },
        ChainValueTestCase {
            description: "an empty object in an array stays, and a quoted colon and braces are text",
            sql: r#"SELECT TO_JSON_STRING(JSON_STRIP_NULLS(JSON '[null,{"x":null},[],{"a":{},"b":":{}"}]', include_arrays => FALSE, remove_empty => TRUE)) AS r"#,
            expected_value: r#"Text("[null,{},[],{\"b\":\":{}\"}]")"#,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            bigquery_column(test_case.sql).as_deref(),
            Ok(test_case.expected_value),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_dotted_json_keys_when_listed_then_object_paths_stay_distinct() {
    let test_cases = [
        ChainValueTestCase {
            description: "a dotted key differs from a nested path, and strict mode skips array elements",
            sql: r#"SELECT ARRAY_TO_STRING(JSON_KEYS(JSON '{"a.b":1,"a":{"b":2},"c":[{"d":3}]}'), '|') AS r"#,
            expected_value: r#"Text("\"a.b\"|a|a.b|c")"#,
        },
        ChainValueTestCase {
            description: "depth counts object edges, not dots in keys",
            sql: r#"SELECT ARRAY_TO_STRING(JSON_KEYS(JSON '{"b":{"x.y":{"z":1}},"a":null}', 2), '|') AS r"#,
            expected_value: r#"Text("a|b|b.\"x.y\"")"#,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            bigquery_column(test_case.sql).as_deref(),
            Ok(test_case.expected_value),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_numeric_pictures_when_cast_to_string_then_rounding_and_padding_match_bigquery() {
    let test_cases = [
        ChainValueTestCase {
            description: "an exact halfway value rounds away from zero, a nearby binary value does not",
            sql: "SELECT CAST(x AS STRING FORMAT '999.99') AS r FROM UNNEST([0.125, 2.675, 999.995]) AS x ORDER BY x",
            expected_value: r#"Text("    .13"), Text("   2.67"), Text(" ###.##")"#,
        },
        ChainValueTestCase {
            description: "scientific ties round away from zero and a carry changes the exponent",
            sql: "SELECT CAST(x AS STRING FORMAT 'S0.000EEEE') AS r FROM UNNEST([-1.0625, 1.0625, 9.9995, 9.99999]) AS x ORDER BY x",
            expected_value: r#"Text("-1.063E+00"), Text("+1.063E+00"), Text("+9.999E+00"), Text("+1.000E+01")"#,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            bigquery_column(test_case.sql).as_deref(),
            Ok(test_case.expected_value),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_bigquery_order_by_when_run_in_a_default_duckdb_session_then_nulls_sort_where_bigquery_puts_them()
 {
    let test_cases = [
        ChainValueTestCase {
            description: "a query's ascending ORDER BY puts NULLs first",
            sql: "SELECT x FROM UNNEST([3, NULL, 1]) AS x ORDER BY x",
            expected_value: "Null, BigInt(1), BigInt(3)",
        },
        ChainValueTestCase {
            description: "a query's descending ORDER BY puts NULLs last",
            sql: "SELECT x FROM UNNEST([3, NULL, 1]) AS x ORDER BY x DESC",
            expected_value: "BigInt(3), BigInt(1), Null",
        },
        ChainValueTestCase {
            description: "an explicit NULLS LAST on an ascending key stays",
            sql: "SELECT x FROM UNNEST([3, NULL, 1]) AS x ORDER BY x ASC NULLS LAST",
            expected_value: "BigInt(1), BigInt(3), Null",
        },
        ChainValueTestCase {
            description: "a window's ascending ORDER BY numbers the NULL row first",
            sql: "SELECT x FROM (SELECT x, ROW_NUMBER() OVER (ORDER BY x) AS r FROM UNNEST([3, NULL, 1]) AS x) ORDER BY r",
            expected_value: "Null, BigInt(1), BigInt(3)",
        },
        ChainValueTestCase {
            description: "an aggregate's ascending ORDER BY reads the NULL first",
            sql: "SELECT STRING_AGG(IFNULL(CAST(x AS STRING), 'null'), ',' ORDER BY x) AS s FROM UNNEST([3, NULL, 1]) AS x",
            expected_value: "Text(\"null,1,3\")",
        },
        ChainValueTestCase {
            description: "ROLLUP's rows ordered by a NULL key put the NULL group and the total first",
            sql: "SELECT COUNT(*) AS n, x FROM UNNEST([1, NULL, 1]) AS x GROUP BY ROLLUP(x) ORDER BY x, n",
            expected_value: "BigInt(1), BigInt(3), BigInt(2)",
        },
        ChainValueTestCase {
            description: "a set operator's ORDER BY puts NULLs first",
            sql: "SELECT x FROM UNNEST([2]) AS x UNION ALL SELECT NULL ORDER BY x",
            expected_value: "Null, BigInt(2)",
        },
        ChainValueTestCase {
            description: "a subquery's ORDER BY with LIMIT keeps the NULL row",
            sql: "SELECT (SELECT x FROM UNNEST([2, NULL]) AS x ORDER BY x LIMIT 1) IS NULL AS r",
            expected_value: "Boolean(true)",
        },
        ChainValueTestCase {
            description: "a pipe's descending ORDER BY puts NULLs last",
            sql: "FROM UNNEST([3, NULL, 1]) AS x |> ORDER BY x DESC |> SELECT x",
            expected_value: "BigInt(3), BigInt(1), Null",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            bigquery_column(test_case.sql).as_deref(),
            Ok(test_case.expected_value),
            "{}",
            test_case.description
        );
    }
}
