//! Databricks vector functions of `ARRAY<FLOAT>`, converted to DuckDB, and the ones refused.

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::conversion::models::{DatabricksType, Element};
use crate::databricks::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

const FIXTURE: &str = "WITH input AS (SELECT * FROM VALUES (1, CAST(-7 AS INT), CAST('a' AS STRING)), \
     (2, CAST(NULL AS INT), CAST(NULL AS STRING)) AS input(ordinal, x1, s)) ";

#[test]
fn given_vector_functions_when_converted_then_duckdb_computes_them_in_double_as_databricks_does() {
    let test_cases = [
        ConvertTestCase {
            description: "VECTOR_L2_DISTANCE sums squared DOUBLE differences in blocks of eight and narrows the root to FLOAT",
            query: "SELECT vector_l2_distance(array(CAST(x1 AS FLOAT)), array(CAST(1 AS FLOAT))) AS d FROM input",
            expected_sql: &[
                "lambda element, slot: (element - (CAST([CAST(1 AS FLOAT)] AS DOUBLE[]))[slot]) * (element - (CAST([CAST(1 AS FLOAT)] AS DOUBLE[]))[slot])",
                "WHEN len([CAST(\"x1\" AS FLOAT)]) <> len([CAST(1 AS FLOAT)]) THEN error('argument rejected: the vectors have different dimensions')",
            ],
            expected_types: &[DatabricksType::Float],
        },
        ConvertTestCase {
            description: "vector functions sum FLOAT products in DOUBLE in blocks of eight and narrow to FLOAT as Java does, raising for unequal dimensions before NULL for a NULL element, NULL for a zero norm",
            query: "SELECT vector_inner_product(array(CAST(x1 AS FLOAT)), array(CAST(x1 AS FLOAT))) AS p, vector_norm(array(CAST(x1 AS FLOAT))) AS n, vector_cosine_similarity(array(CAST(x1 AS FLOAT)), array(CAST(x1 AS FLOAT))) AS c FROM input",
            expected_sql: &[
                "CASE WHEN [CAST(\"x1\" AS FLOAT)] IS NULL OR [CAST(\"x1\" AS FLOAT)] IS NULL THEN NULL \
             WHEN len([CAST(\"x1\" AS FLOAT)]) <> len([CAST(\"x1\" AS FLOAT)]) THEN error('argument rejected: the vectors have different dimensions') \
             WHEN list_count([CAST(\"x1\" AS FLOAT)]) < len([CAST(\"x1\" AS FLOAT)]) OR",
                "lambda element: list_reduce(list_concat(list_transform(range(0, len(element) // 8), \
             lambda slot: element[8 * slot + 1] + element[8 * slot + 2]",
                "lambda total: (CASE WHEN isfinite(total) AND abs(total) >= 3.4028235677973366e38",
                "lambda element: CASE WHEN sqrt(element[2] * element[3]) = 0 THEN NULL \
             ELSE CAST(element[1] / sqrt(element[2] * element[3]) AS FLOAT) END)[1] END AS \"c\"",
            ],
            expected_types: &[
                DatabricksType::Float,
                DatabricksType::Float,
                DatabricksType::Float,
            ],
        },
        ConvertTestCase {
            description: "VECTOR_NORMALIZE divides each element by the DOUBLE norm and narrows it to FLOAT, written as Java writes FLOAT",
            query: "SELECT vector_normalize(array(CAST(x1 AS FLOAT))) AS v FROM input",
            expected_sql: &[
                "WHEN len([CAST(\"x1\" AS FLOAT)]) = 0 THEN [CAST(\"x1\" AS FLOAT)]",
                "lambda total: CASE WHEN total = 0 THEN NULL ELSE list_transform(CAST([CAST(\"x1\" AS FLOAT)] AS DOUBLE[]), lambda element: CAST(element / total AS FLOAT)) END",
                "WHEN CAST(printf('%.0e', abs(element)) AS FLOAT) = abs(element) THEN printf('%.0e', abs(element))",
                "abs(element) >= 16777216",
                "OR (element <> 0 AND (abs(element) < 1.1754943508222875e-38 \
         OR (abs(element) < 1e-3 AND CAST(abs(element) AS DOUBLE) = power(2.0, round(log2(abs(element)))))))",
            ],
            expected_types: &[DatabricksType::Array(Element::Float)],
        },
        ConvertTestCase {
            description: "VECTOR_SUM adds the valid vectors in FLOAT where every order of addition gives one value, raising otherwise and for unequal dimensions",
            query: "SELECT vector_sum(array(CAST(x1 AS FLOAT))) AS v FROM input",
            expected_sql: &[
                "lambda element: element IS NOT NULL AND list_count(element) = len(element))], lambda total:",
                "THEN error('argument rejected: the vectors have different dimensions')",
                "WHEN len(total) <= 2 OR (list_bool_and(list_transform(flatten(total), lambda element: element * 1 = trunc(element * 1)))",
                "lambda vector_sum_a, vector_sum_b: vector_sum_a + vector_sum_b",
                "float_sum_order#?: a FLOAT vector sum whose value depends on the order of addition",
            ],
            expected_types: &[DatabricksType::Array(Element::Float)],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        for expected in test_case.expected_sql {
            assert!(
                converted.sql.contains(expected),
                "{}: {}",
                test_case.description,
                converted.sql
            );
        }
        let types: Vec<DatabricksType> = converted
            .columns
            .iter()
            .map(|(_, data_type)| *data_type)
            .collect();
        assert_eq!(types, test_case.expected_types, "{}", test_case.description);
    }
}

#[test]
fn given_a_vector_function_no_recording_shows_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "VECTOR_NORM of a degree other than the default L2",
            query: "SELECT vector_norm(array(CAST(x1 AS FLOAT)), 1.0) AS n FROM input",
            expected_reason: "outside its rewrite",
        },
        RefuseTestCase {
            description: "VECTOR_AVG, whose FLOAT mean depends on the order rows arrive in a way no rule reproduces",
            query: "SELECT vector_avg(array(CAST(x1 AS FLOAT))) AS v FROM input",
            expected_reason: "VECTOR_AVG",
        },
        RefuseTestCase {
            description: "VECTOR_SUM as a window function",
            query: "SELECT vector_sum(array(CAST(x1 AS FLOAT))) OVER (ORDER BY ordinal) AS v FROM input",
            expected_reason: "VECTOR_SUM",
        },
    ];
    for test_case in test_cases {
        let reason = analyze(&format!("{FIXTURE}{}", test_case.query))
            .expect_err(test_case.description)
            .reason;
        assert!(
            reason.contains(test_case.expected_reason),
            "{}: {reason}",
            test_case.description
        );
    }
}
