use crate::helpers::{convert_outcome, converted_first_value, converted_run_error, run_convert};
use crate::test_types::{ChainValueTestCase, ConvertTestCase, RunErrorTestCase};

#[test]
fn given_mixed_variant_groups_when_only_text_is_read_then_the_first_type_does_not_matter() {
    let test_cases = [
        ChainValueTestCase {
            description: "fixed-point keys first still produce one group",
            sql: "WITH src AS (SELECT 0.10 AS n, 0.1::FLOAT AS f) \
                  SELECT COUNT(*)::VARCHAR AS r FROM (SELECT v::VARCHAR AS t, COUNT(*) AS c \
                  FROM (SELECT TO_VARIANT(n) AS v FROM src UNION ALL SELECT TO_VARIANT(f) FROM src) GROUP BY v)",
            expected_value: "1",
        },
        ChainValueTestCase {
            description: "trim fractional zeroes alone, leaving significant integer zeroes",
            sql: "WITH src AS (SELECT 10.00 AS n, 10::FLOAT AS f) \
                  SELECT v::VARCHAR AS t FROM (SELECT TO_VARIANT(f) AS v FROM src UNION ALL SELECT TO_VARIANT(n) FROM src) GROUP BY v",
            expected_value: "10",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_first_value(test_case.sql),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_float_between_cents_when_grouping_then_do_not_round_it_into_a_decimal_key() {
    let test_cases = [RunErrorTestCase {
        description: "a nearby value cannot join the 0.10 group",
        sql: "WITH src AS (SELECT 0.10 AS n, 0.101::FLOAT AS f) \
              SELECT v::VARCHAR AS t FROM (SELECT TO_VARIANT(f) AS v FROM src UNION ALL SELECT TO_VARIANT(n) FROM src) GROUP BY v",
        expected_mention: "numeric VARIANT group key",
    }];
    for test_case in test_cases {
        let error = converted_run_error(test_case.sql);
        assert!(
            error
                .as_deref()
                .is_some_and(|message| message.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_paired_not_in_when_converting_then_only_proven_conditions_pass() {
    let test_cases = [
        ConvertTestCase {
            description: "Snowflake can reject two probes of a nullable column even in WHERE",
            sql: "SELECT order_id FROM orders WHERE (order_id NOT IN (SELECT order_id FROM orders)) \
                  OR quantity NOT IN (SELECT ORDER_ID FROM ORDERS)",
            flags: &["--project", "tests/cli/fixtures/integer_orders"],
            mention: "2031",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "filtering the subquery does not prevent error 2031",
            sql: "SELECT order_id FROM orders WHERE order_id NOT IN (SELECT order_id FROM orders WHERE order_id IS NOT NULL) \
                  OR quantity NOT IN (SELECT order_id FROM orders WHERE order_id IS NOT NULL)",
            flags: &["--project", "tests/cli/fixtures/integer_orders"],
            mention: "2031",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "Snowflake projects FALSE instead of NULL for (NULL,1), (NULL,NULL) and (1,NULL)",
            sql: "WITH ids AS (SELECT column1::NUMBER(10,0) AS id FROM VALUES (1),(1)) \
                  SELECT (order_id NOT IN (SELECT id FROM ids) OR quantity NOT IN (SELECT id FROM ids)) AS v FROM orders",
            flags: &["--project", "tests/cli/fixtures/integer_orders"],
            mention: "FALSE",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "CASE WHEN takes the same branch for FALSE and NULL",
            sql: "WITH ids AS (SELECT column1::NUMBER(10,0) AS id FROM VALUES (1),(1)) \
                  SELECT CASE WHEN order_id NOT IN (SELECT id FROM ids) OR quantity NOT IN (SELECT id FROM ids) THEN 1 ELSE 0 END AS v FROM orders",
            flags: &["--project", "tests/cli/fixtures/integer_orders"],
            mention: "",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "WHERE keeps two probes of a proven non-null set",
            sql: "WITH ids AS (SELECT column1::NUMBER(10,0) AS id FROM VALUES (1),(1)) \
                  SELECT order_id FROM orders WHERE order_id NOT IN (SELECT id FROM ids) OR quantity NOT IN (SELECT id FROM ids)",
            flags: &["--project", "tests/cli/fixtures/integer_orders"],
            mention: "",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "one NOT IN in WHERE still converts",
            sql: "SELECT order_id FROM orders WHERE order_id NOT IN (SELECT quantity FROM orders)",
            flags: &["--project", "tests/cli/fixtures/integer_orders"],
            mention: "",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "the guard does not combine different subqueries",
            sql: "SELECT order_id FROM orders WHERE order_id NOT IN (SELECT quantity FROM orders) OR quantity NOT IN (SELECT order_id FROM orders)",
            flags: &["--project", "tests/cli/fixtures/integer_orders"],
            mention: "",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "two positive membership tests still convert",
            sql: "SELECT order_id FROM orders WHERE order_id IN (SELECT quantity FROM orders) OR quantity IN (SELECT quantity FROM orders)",
            flags: &["--project", "tests/cli/fixtures/integer_orders"],
            mention: "",
            expected_outcome: convert_outcome(0, true),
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

#[test]
fn given_a_helper_whose_error_message_holds_a_semicolon_when_converting_then_databricks_reads_it() {
    let test_cases = [ConvertTestCase {
        description: "Snowflake reaches Databricks through a helper whose error message holds a semicolon",
        sql: "WITH input AS (SELECT 1 AS ordinal, CAST('[0,2,0]' AS VARCHAR) AS a) SELECT ROUND(GET(VECTOR_NORMALIZE(CAST(PARSE_JSON(a)::ARRAY AS VECTOR(INT, 3)))::ARRAY, 1)::FLOAT, 3) AS e1 FROM input",
        flags: &["--dialect", "snowflake", "--target", "databricks"],
        mention: "sqlbabel convert: done, converted",
        expected_outcome: convert_outcome(0, true),
    }];
    for test_case in test_cases {
        assert_eq!(
            run_convert(test_case.sql, test_case.flags, test_case.mention),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_tuple_in_calling_a_volatile_function_when_converting_then_it_is_refused() {
    let test_cases = [ConvertTestCase {
        description: "a tuple IN whose values call a volatile function refuses: each item would call it again",
        sql: "SELECT (LOOKBACK(), 1) IN ((1, 1), (2, 1)) AS hit",
        flags: &["--project", "tests/cli/fixtures/volatile_lookback"],
        mention: "IN of a tuple calling a volatile function",
        expected_outcome: convert_outcome(1, false),
    }];
    for test_case in test_cases {
        assert_eq!(
            run_convert(test_case.sql, test_case.flags, test_case.mention),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_tuple_in_against_a_subquery_when_converting_then_it_is_refused() {
    let test_cases = [
        ConvertTestCase {
            description: "NOT IN a subquery with a NULL second column, which Snowflake answers with no rows",
            sql: "SELECT x FROM (SELECT 1 AS x, 2 AS y) AS t WHERE (x, y) NOT IN (SELECT 3, NULL)",
            flags: &[],
            mention: "IN of a tuple against a subquery",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "NOT IN a subquery with a NULL first column",
            sql: "SELECT x FROM (SELECT 1 AS x, 2 AS y) AS t WHERE (x, y) NOT IN (SELECT NULL, 4)",
            flags: &[],
            mention: "IN of a tuple against a subquery",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "IN a subquery with a NULL first column",
            sql: "SELECT x FROM (SELECT 1 AS x, 2 AS y) AS t WHERE (x, y) IN (SELECT NULL, 2)",
            flags: &[],
            mention: "IN of a tuple against a subquery",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "IN a subquery with a NULL second column",
            sql: "SELECT x FROM (SELECT 1 AS x, 2 AS y) AS t WHERE (x, y) IN (SELECT 1, NULL)",
            flags: &[],
            mention: "IN of a tuple against a subquery",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "IN a subquery returning no rows",
            sql: "SELECT x FROM (SELECT 1 AS x, 2 AS y) AS t WHERE (x, y) IN (SELECT 1, 2 WHERE FALSE)",
            flags: &[],
            mention: "IN of a tuple against a subquery",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "NOT IN a subquery returning no rows",
            sql: "SELECT x FROM (SELECT 1 AS x, 2 AS y) AS t WHERE (x, y) NOT IN (SELECT 1, 2 WHERE FALSE)",
            flags: &[],
            mention: "IN of a tuple against a subquery",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "IN a subquery of columns that are never NULL",
            sql: "SELECT x FROM (SELECT 1 AS x, 2 AS y) AS t WHERE (x, y) IN (SELECT 1, 2)",
            flags: &[],
            mention: "IN of a tuple against a subquery",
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

#[test]
fn given_a_bitmap_when_a_position_is_outside_the_bucket_then_raise() {
    let test_cases = [
        RunErrorTestCase {
            description: "the next bucket must not wrap to zero",
            sql: "SELECT BITMAP_COUNT(BITMAP_CONSTRUCT_AGG(32768)) AS r",
            expected_mention: "Bitmap bit position",
        },
        RunErrorTestCase {
            description: "a negative position must not become array element zero",
            sql: "SELECT BITMAP_TO_ARRAY(BITMAP_CONSTRUCT_AGG(-1)) AS r",
            expected_mention: "Bitmap bit position",
        },
    ];
    for test_case in test_cases {
        let error = converted_run_error(test_case.sql);
        assert!(
            error
                .as_deref()
                .is_some_and(|message| message.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_english_collation_when_comparing_then_break_ties_only_after_the_whole_word() {
    let test_cases = [
        ChainValueTestCase {
            description: "the second letter matters more than the first letter's case",
            sql: "SELECT IFF(('Aa' COLLATE 'en') < 'ab', 'yes', 'no') AS r",
            expected_value: "yes",
        },
        ChainValueTestCase {
            description: "lowercase comes first even at the end of the alphabet",
            sql: "SELECT IFF(COLLATE('z', 'en') < 'Z', 'yes', 'no') AS r",
            expected_value: "yes",
        },
        ChainValueTestCase {
            description: "the trim modifier does not change the returned string",
            sql: "SELECT COLLATE('Ab  ', 'en-ci-rtrim') AS r",
            expected_value: "Ab  ",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_first_value(test_case.sql),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_percentile_when_outside_small_exact_midpoints_then_raise() {
    let test_cases = [
        RunErrorTestCase {
            description: "combining two small groups still checks the pooled observation count",
            sql: "SELECT APPROX_PERCENTILE_ESTIMATE(APPROX_PERCENTILE_COMBINE(st), 0.5) AS r \
                  FROM (SELECT column1, APPROX_PERCENTILE_ACCUMULATE(column2) AS st \
                  FROM VALUES (1,1),(1,2),(1,3),(2,4),(2,5),(2,6),(2,7) GROUP BY column1)",
            expected_mention: "six uncompressed observations",
        },
        RunErrorTestCase {
            description: "repeats still contribute to the sample size",
            sql: "SELECT APPROX_PERCENTILE(column1,0.5) AS r FROM VALUES (1),(2),(3),(4),(5),(6),(6)",
            expected_mention: "six uncompressed observations",
        },
        RunErrorTestCase {
            description: "a window cannot silently round a wide integer",
            sql: "SELECT APPROX_PERCENTILE(9007199254740993,0.5) OVER () AS r",
            expected_mention: "quarter steps",
        },
        RunErrorTestCase {
            description: "a fractional observation outside the exact grid",
            sql: "SELECT APPROX_PERCENTILE_ESTIMATE(APPROX_PERCENTILE_ACCUMULATE(0.1::FLOAT),0.5) AS r",
            expected_mention: "quarter steps",
        },
    ];
    for test_case in test_cases {
        let error = converted_run_error(test_case.sql);
        assert!(
            error
                .as_deref()
                .is_some_and(|message| message.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_narrow_whole_number_when_reading_a_top_k_key_then_it_is_an_integer() {
    let test_cases = [ChainValueTestCase {
        description: "a narrow decimal key retains its integer tag in the result array",
        sql: "SELECT IFF(IS_INTEGER(APPROX_TOP_K(1::NUMBER(9,0))[0][0]), 'yes', 'no') AS r",
        expected_value: "yes",
    }];
    for test_case in test_cases {
        assert_eq!(
            converted_first_value(test_case.sql),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_top_k_when_counts_are_not_proven_then_raise_before_returning_a_rank() {
    let test_cases = [
        RunErrorTestCase {
            description: "three distinct keys evict a counter even if the winner looks clear",
            sql: "SELECT APPROX_TOP_K(column1,1,2) AS r FROM VALUES (1),(1),(1),(2),(3)",
            expected_mention: "counter capacity",
        },
        RunErrorTestCase {
            description: "a tie across the cutoff makes the second key ambiguous",
            sql: "SELECT APPROX_TOP_K(column1,2) AS r FROM VALUES ('x'),('x'),('b'),('c')",
            expected_mention: "frequencies tie",
        },
        RunErrorTestCase {
            description: "a tie inside the output leaves its order unspecified",
            sql: "SELECT APPROX_TOP_K(column1,2) OVER () AS r FROM VALUES ('x'),('y')",
            expected_mention: "frequencies tie",
        },
    ];
    for test_case in test_cases {
        let error = converted_run_error(test_case.sql);
        assert!(
            error
                .as_deref()
                .is_some_and(|message| message.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_nanoseconds_read_as_a_timestamp_ltz_when_running_then_they_raise() {
    let test_cases = [RunErrorTestCase {
        description: "TO_TIMESTAMP_LTZ of a TIMESTAMP_NTZ(9) beside another TIMESTAMP_LTZ raises \
                      rather than dropping the nanoseconds DuckDB's TIMESTAMPTZ cannot hold",
        sql: "SELECT IFF(TRUE, TO_TIMESTAMP_LTZ('2024-01-02 00:00:00.123456789'::TIMESTAMP_NTZ), \
              '2024-01-03 00:00:00'::TIMESTAMP_LTZ) AS t",
        expected_mention: "timestamp_tz_submicro",
    }];
    for test_case in test_cases {
        assert!(
            converted_run_error(test_case.sql)
                .is_some_and(|error| error.contains(test_case.expected_mention)),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_typed_number_step_the_databricks_writer_cannot_lower_in_place_when_converting_then_the_unstepped_program_converts()
 {
    let test_cases = [
        ConvertTestCase {
            description: "Snowflake's COUNT(*) * 2 in a QUALIFY majority filter reaches Databricks",
            sql: "WITH input AS ( SELECT 1 AS ordinal, CAST('a' AS VARCHAR) AS g, CAST('x' AS VARCHAR) AS h, CAST(1 AS NUMBER(10,0)) AS n UNION ALL SELECT 2 AS ordinal, CAST('a' AS VARCHAR) AS g, CAST('x' AS VARCHAR) AS h, CAST(2 AS NUMBER(10,0)) AS n UNION ALL SELECT 3 AS ordinal, CAST('a' AS VARCHAR) AS g, CAST('y' AS VARCHAR) AS h, CAST(3 AS NUMBER(10,0)) AS n UNION ALL SELECT 4 AS ordinal, CAST('b' AS VARCHAR) AS g, CAST('x' AS VARCHAR) AS h, CAST(4 AS NUMBER(10,0)) AS n UNION ALL SELECT 5 AS ordinal, CAST('b' AS VARCHAR) AS g, CAST('z' AS VARCHAR) AS h, CAST(NULL AS NUMBER(10,0)) AS n UNION ALL SELECT 6 AS ordinal, CAST('b' AS VARCHAR) AS g, CAST('z' AS VARCHAR) AS h, CAST(6 AS NUMBER(10,0)) AS n UNION ALL SELECT 7 AS ordinal, CAST('b' AS VARCHAR) AS g, CAST('z' AS VARCHAR) AS h, CAST(7 AS NUMBER(10,0)) AS n ) SELECT g, h, COUNT(*) AS c, SUM(COUNT(*)) OVER (PARTITION BY g) AS t, RANK() OVER (PARTITION BY g ORDER BY SUM(n) DESC NULLS LAST) AS r, MAX(SUM(n)) OVER () AS m FROM input GROUP BY g, h QUALIFY COUNT(*) * 2 > SUM(COUNT(*)) OVER (PARTITION BY g) OR COUNT(*) = 1 ORDER BY g, h",
            flags: &["--dialect", "snowflake", "--target", "databricks"],
            mention: "sqlbabel convert: done, converted",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "Snowflake's RATIO_TO_REPORT over NUMBER reaches Databricks with its divide inside the window expression",
            sql: "WITH input AS ( SELECT 1 AS ordinal, CAST('a' AS VARCHAR) AS g, CAST(10.00 AS NUMBER(18,2)) AS x, CAST('p' AS VARCHAR) AS k UNION ALL SELECT 2 AS ordinal, CAST('a' AS VARCHAR) AS g, CAST(10.00 AS NUMBER(18,2)) AS x, CAST('q' AS VARCHAR) AS k UNION ALL SELECT 3 AS ordinal, CAST('a' AS VARCHAR) AS g, CAST(10.00 AS NUMBER(18,2)) AS x, CAST('r' AS VARCHAR) AS k UNION ALL SELECT 4 AS ordinal, CAST('b' AS VARCHAR) AS g, CAST(-5.50 AS NUMBER(18,2)) AS x, CAST('s' AS VARCHAR) AS k UNION ALL SELECT 5 AS ordinal, CAST('b' AS VARCHAR) AS g, CAST(16.50 AS NUMBER(18,2)) AS x, CAST('t' AS VARCHAR) AS k ) SELECT k, RATIO_TO_REPORT(x) OVER (PARTITION BY g) AS r, ROUND(RATIO_TO_REPORT(x) OVER (PARTITION BY g), 4) AS r4 FROM input",
            flags: &["--dialect", "snowflake", "--target", "databricks"],
            mention: "sqlbabel convert: done, converted",
            expected_outcome: convert_outcome(0, true),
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

#[test]
fn given_a_typed_number_step_in_a_class_with_no_proof_for_its_writer_when_converting_then_strict_refuses_it_and_the_default_names_it_unverified()
 {
    let unproven = "WITH input AS (SELECT CAST(1.5 AS NUMBER(20,4)) AS x, CAST(2.25 AS NUMBER(18,4)) AS y) SELECT x * y AS p FROM input";
    let proven = "WITH input AS (SELECT CAST(1.5 AS NUMBER(10,2)) AS x, CAST(2.25 AS NUMBER(10,2)) AS y) SELECT x * y AS p FROM input";
    let unproven_bigquery = "WITH input AS (SELECT CAST(1.5 AS NUMBER(3,2)) AS x, CAST(2.5 AS NUMBER(2,1)) AS y) SELECT x / y AS q FROM input";
    let unproven_clickhouse = "WITH input AS (SELECT CAST(1.5 AS NUMBER(12,9)) AS x, CAST(2.5 AS NUMBER(20,9)) AS y) SELECT x / y AS q FROM input";
    let test_cases = [
        ConvertTestCase {
            description: "a folded literal quotient uses the proven BigQuery divide step",
            sql: "SELECT 1/3",
            flags: &["--dialect", "snowflake", "--target", "bigquery", "--strict"],
            mention: "sqlbabel convert: done, converted",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "Databricks preserves the standalone quotient label",
            sql: "SELECT 1/3",
            flags: &[
                "--dialect",
                "snowflake",
                "--target",
                "databricks",
                "--strict",
            ],
            mention: "sqlbabel convert: done, converted",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "--strict refuses a 38-digit product whose operand scales sum past 6",
            sql: unproven,
            flags: &[
                "--dialect",
                "snowflake",
                "--target",
                "databricks",
                "--strict",
            ],
            mention: "`unproven_step_class`, which the policy refuses",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "the default converts the product and names it unverified",
            sql: unproven,
            flags: &["--dialect", "snowflake", "--target", "databricks"],
            mention: "unproven_step_class",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "--strict converts a product in a class with a proof",
            sql: proven,
            flags: &[
                "--dialect",
                "snowflake",
                "--target",
                "databricks",
                "--strict",
            ],
            mention: "sqlbabel convert: done, converted",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "--strict refuses a NUMERIC quotient in a class with no bigquery proof",
            sql: unproven_bigquery,
            flags: &["--dialect", "snowflake", "--target", "bigquery", "--strict"],
            mention: "`unproven_step_class`, which the policy refuses",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "the default converts a NUMERIC quotient for bigquery and names it unverified",
            sql: unproven_bigquery,
            flags: &["--dialect", "snowflake", "--target", "bigquery"],
            mention: "unproven_step_class",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "--strict converts a product in a class with a bigquery proof",
            sql: proven,
            flags: &["--dialect", "snowflake", "--target", "bigquery", "--strict"],
            mention: "sqlbabel convert: done, converted",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "--strict refuses a quotient in a class with no clickhouse proof",
            sql: unproven_clickhouse,
            flags: &[
                "--dialect",
                "snowflake",
                "--target",
                "clickhouse",
                "--strict",
            ],
            mention: "`unproven_step_class`, which the policy refuses",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "the default converts a quotient for clickhouse and names it unverified",
            sql: unproven_clickhouse,
            flags: &["--dialect", "snowflake", "--target", "clickhouse"],
            mention: "unproven_step_class",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "--strict converts a product in a class with a clickhouse proof",
            sql: proven,
            flags: &[
                "--dialect",
                "snowflake",
                "--target",
                "clickhouse",
                "--strict",
            ],
            mention: "sqlbabel convert: done, converted",
            expected_outcome: convert_outcome(0, true),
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
