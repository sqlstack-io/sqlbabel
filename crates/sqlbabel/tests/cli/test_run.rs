use crate::helpers::{convert_streams, converted_first_value, parquet_run, project_run};
use crate::test_types::{ParquetRunTestCase, ProjectFile, RunTestCase, ValueTestCase};

/// Orders with a decimal amount and a lower-case quoted column, in a qualified source.
const SOURCES: ProjectFile = ProjectFile {
    path: "sources/shop.yml",
    repository: &[],
    text: "sources:\n  - name: orders\n    database: raw\n    schema: shop\n    columns:\n      - name: id\n        type: INTEGER\n      - name: amount\n        type: NUMBER(10,2)\n      - name: '\"note\"'\n        type: VARCHAR\n  - name: customers\n    columns:\n      - name: id\n        type: INTEGER\n",
};
/// The orders as CSV, its header in lower case and one note empty.
const ORDERS_CSV: ProjectFile = ProjectFile {
    path: "data/orders.csv",
    repository: &[],
    text: "id,amount,note\n2,7.5,late\n1,2.25,\n",
};
const ORDERED: &str = "SELECT id, amount * 2 AS doubled FROM raw.shop.orders ORDER BY id";
const UNORDERED: &str = "SELECT id, \"note\" FROM raw.shop.orders";

#[test]
fn given_numeric_text_when_combining_bits_then_each_value_rounds_before_the_aggregate() {
    let test_cases = [
        ValueTestCase {
            description: "round 6.6 to seven before masking",
            sql: "SELECT BITAND_AGG(x)::VARCHAR AS v FROM VALUES ('6.6'), ('3') AS t(x)",
            expected_value: "3",
        },
        ValueTestCase {
            description: "round signed halves away from zero",
            sql: "SELECT BITXOR_AGG(x)::VARCHAR AS v FROM VALUES ('-2.5'), ('2.5') AS t(x)",
            expected_value: "-2",
        },
        ValueTestCase {
            description: "retain ten whole digits",
            sql: "SELECT BITOR_AGG(x)::VARCHAR AS v FROM VALUES ('1000000001'), ('1000000001') AS t(x)",
            expected_value: "1000000001",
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
fn given_a_constructed_string_array_when_indexing_its_structured_cast_then_the_result_is_text() {
    let test_cases = [
        ValueTestCase {
            description: "the first string has no JSON quotes",
            sql: "SELECT CAST(ARRAY_CONSTRUCT('a') AS ARRAY(VARCHAR))[0] AS v",
            expected_value: "a",
        },
        ValueTestCase {
            description: "a zero-based index feeds a text operation",
            sql: "SELECT UPPER(CAST(ARRAY_CONSTRUCT('a','blue') AS ARRAY(VARCHAR))[1]) AS v",
            expected_value: "BLUE",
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
fn given_variant_dates_when_ordering_then_date_keys_keep_their_type() {
    let test_cases = [
        ValueTestCase {
            description: "MAX_BY skips a SQL NULL date",
            sql: "SELECT MAX_BY(v,TO_VARIANT(d::DATE)) AS a FROM VALUES \
                  ('x','2025-01-01'), ('y',NULL), ('z','2024-12-31') AS t(v,d)",
            expected_value: "x",
        },
        ValueTestCase {
            description: "an explicit cast orders the array by date rather than by value",
            sql: "SELECT TO_JSON(ARRAY_AGG(v) WITHIN GROUP (ORDER BY d::DATE::VARIANT)) AS a \
                  FROM VALUES ('a','2025-01-01'), ('z','2024-12-31') AS t(v,d)",
            expected_value: r#"["z","a"]"#,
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
fn given_float_containers_when_deduplicating_then_distinct_keeps_adjacent_doubles() {
    let test_cases = [
        ValueTestCase {
            description: "the object keeps its FLOAT type through a CTE",
            sql: "WITH t AS (SELECT OBJECT_CONSTRUCT('n', v::FLOAT) AS doc FROM VALUES \
                  (1.5), (1.5), (1.5000000000000002) AS i(v)) \
                  SELECT COUNT(*)::VARCHAR AS n FROM (SELECT DISTINCT doc FROM t) AS d",
            expected_value: "2",
        },
        ValueTestCase {
            description: "adjacent doubles render alike but remain distinct in an array",
            sql: "SELECT COUNT(*)::VARCHAR AS n FROM (SELECT DISTINCT ARRAY_CONSTRUCT(v::FLOAT) AS a \
                  FROM VALUES (1.5), (1.5), (1.5000000000000002) AS i(v)) AS d",
            expected_value: "2",
        },
        ValueTestCase {
            description: "computed object keys are sorted before hashing",
            sql: "SELECT COUNT(*)::VARCHAR AS n FROM (SELECT DISTINCT OBJECT_CONSTRUCT(k, v::FLOAT, j, w::FLOAT) AS a \
                  FROM VALUES ('a',1,'b',2),('b',2,'a',1) AS i(k,v,j,w)) AS d",
            expected_value: "1",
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
    let (_, diagnostics) = convert_streams(
        "SELECT DISTINCT ARRAY_CONSTRUCT(1.5::FLOAT, 2) AS a",
        &["--no-config"],
    );
    assert!(diagnostics.contains("SBL0003"), "{diagnostics}");
}

#[test]
fn given_quoted_timestamp_fields_when_formatting_then_literal_text_keeps_its_case() {
    let test_cases = [
        ValueTestCase {
            description: "the suffix is literal text, not an offset conversion",
            sql: r#"SELECT TO_VARCHAR('2026-01-01'::TIMESTAMP_NTZ, 'YYYY-MM-DD"T"HH24:MI:SS"+00:00"') AS v"#,
            expected_value: "2026-01-01T00:00:00+00:00",
        },
        ValueTestCase {
            description: "quoted fields and percent signs do not become strftime instructions",
            sql: r#"SELECT TO_CHAR('2025-02-03'::DATE, 'DD" days %Y MM"') AS v"#,
            expected_value: "03 days %Y MM",
        },
        ValueTestCase {
            description: "a literal percent-n before terminal nanoseconds remains text",
            sql: r#"SELECT TO_CHAR('2025-02-03 05:06:07.123456789'::TIMESTAMP_NTZ, '"%n"SS.FF9') AS r"#,
            expected_value: "%n07.123456789",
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
fn given_offset_text_when_reading_fields_then_each_row_keeps_its_wall_clock() {
    let test_cases = [
        ValueTestCase {
            description: "equal instants on opposite sides of New Year have different years",
            sql: "SELECT COUNT(DISTINCT YEAR(v::TIMESTAMP_TZ))::VARCHAR AS years FROM VALUES \
                  ('2025-01-01 00:15:00 +02:00'), ('2024-12-31 22:15:00 +00:00'), (NULL) AS t(v)",
            expected_value: "2",
        },
        ValueTestCase {
            description: "a negative offset leaves the date on the previous day",
            sql: "SELECT v::TIMESTAMP_TZ::DATE::VARCHAR AS d FROM VALUES ('2024-12-31 23:15:00 -02:00') AS t(v)",
            expected_value: "2024-12-31",
        },
        ValueTestCase {
            description: "a named second VALUES column keeps both clocks through a CTE",
            sql: "WITH t AS (SELECT i.v::TIMESTAMP_TZ AS ts FROM VALUES \
                  (1,'2025-01-01 00:15:00 +02:00'), (2,'2024-12-31 22:15:00 +00:00'), \
                  (3,NULL) AS i(id,v)) SELECT COUNT(DISTINCT YEAR(ts))::VARCHAR AS years FROM t",
            expected_value: "2",
        },
        ValueTestCase {
            description: "a named offset column truncates to midnight in its own half-hour offset",
            sql: "WITH t AS (SELECT v::TIMESTAMP_TZ AS ts FROM VALUES \
                  ('2025-01-01 00:15:00 +05:30') AS i(v)) SELECT \
                  (DATE_TRUNC('day', ts) = '2024-12-31 18:30:00 +00:00'::TIMESTAMP_TZ)::VARCHAR AS r FROM t",
            expected_value: "true",
        },
        ValueTestCase {
            description: "midnight at +02 is 22:00 UTC on the previous day",
            sql: "WITH t AS (SELECT '2025-01-01 00:15:00 +02:00'::TIMESTAMP_TZ AS ts) \
                  SELECT (DATE_TRUNC('day', ts) = '2024-12-31 22:00:00 +00:00'::TIMESTAMP_TZ)::VARCHAR AS r FROM t",
            expected_value: "true",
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
fn given_a_fraction_when_formatting_then_only_nanoseconds_require_a_terminal_field() {
    let test_cases = [
        ValueTestCase {
            description: "a separator would overwrite the seventh digit",
            sql: "SELECT TO_CHAR('2025-02-03 05:06:07.123456789'::TIMESTAMP_NTZ, 'FF9-') AS r",
            expected_value: "overwrites nanoseconds",
        },
        ValueTestCase {
            description: "a quoted suffix is still a suffix",
            sql: r#"SELECT TO_CHAR('2025-02-03 05:06:07.123456789'::TIMESTAMP_NTZ, 'FF9"Z"') AS r"#,
            expected_value: "overwrites nanoseconds",
        },
        ValueTestCase {
            description: "bare ff inherits precision nine",
            sql: "SELECT TO_VARCHAR('2025-02-03 05:06:07.123456789'::TIMESTAMP_NTZ, 'SS.ff YYYY') AS r",
            expected_value: "overwrites nanoseconds",
        },
    ];
    for test_case in test_cases {
        let (stdout, stderr) = convert_streams(test_case.sql, &["--no-config"]);
        assert!(
            stdout.is_empty() && stderr.contains(test_case.expected_value),
            "{}: {stdout}{stderr}",
            test_case.description
        );
    }
    assert_eq!(
        converted_first_value(
            "SELECT TO_CHAR('2025-02-03 05:06:07.123456789'::TIMESTAMP_NTZ, 'FF6-FF9') AS r"
        ),
        "123456-123456789"
    );
}

#[test]
fn given_a_projected_offset_literal_when_running_in_both_modes_then_exact_reads_need_no_permissions()
 {
    let test_cases = [
        ValueTestCase {
            description: "local year",
            sql: "YEAR(z)",
            expected_value: "2025",
        },
        ValueTestCase {
            description: "zoned instant",
            sql: "z",
            expected_value: "2025-01-01 00:15:00+00",
        },
        ValueTestCase {
            description: "local time",
            sql: "TO_TIME(z)",
            expected_value: "00:15:00",
        },
        ValueTestCase {
            description: "instant comparison",
            sql: "z = z",
            expected_value: "true",
        },
    ];
    for test_case in test_cases {
        let sql = format!(
            "WITH t AS (SELECT '2025-01-01 00:15:00 +00:00'::TIMESTAMP_TZ AS z) \
             SELECT {} AS v FROM t",
            test_case.sql
        );
        for flags in [&["--no-config"][..], &["--no-config", "--strict"]] {
            let outcome = project_run(&[], &sql, flags);
            assert_eq!(
                outcome.exit_code,
                Some(0),
                "{} {flags:?}: {}",
                test_case.description,
                outcome.stderr
            );
            assert_eq!(
                outcome.stdout,
                format!("V\n{}\n", test_case.expected_value),
                "{} {flags:?}",
                test_case.description
            );
            assert!(
                !outcome.stderr.contains("known difference"),
                "{} {flags:?}: {}",
                test_case.description,
                outcome.stderr
            );
        }
    }
}

#[test]
fn given_fixtures_when_running_a_query_then_it_prints_the_rows_and_checks_them_against_expect() {
    let test_cases = [
        RunTestCase {
            description: "strict mode refuses a projected instant one nanosecond past the second",
            files: &[],
            sql: "WITH t AS (SELECT '2025-01-01 00:15:00.000000001 +00:00'::TIMESTAMP_TZ AS z) SELECT z AS v FROM t",
            flags: &["--no-config", "--strict"],
            expected_exit: Some(1),
            expected_stdout: "",
            expected_stderr_mention: "Zoned timestamps finer than a microsecond",
        },
        RunTestCase {
            description: "a projected nullable constant set needs both permissions",
            files: &[ProjectFile {
                path: "sqlbabel.toml",
                repository: &[],
                text: "[allow]\nall = true\nnot_in_nullable = false\n",
            }],
            sql: "SELECT 2 NOT IN (SELECT 1 UNION ALL SELECT NULL) AS v",
            flags: &[],
            expected_exit: Some(1),
            expected_stdout: "",
            expected_stderr_mention: "error 2031",
        },
        RunTestCase {
            description: "allowing both NOT IN differences exposes DuckDB's NULL result",
            files: &[],
            sql: "SELECT 2 NOT IN (SELECT 1 UNION ALL SELECT NULL) AS v",
            flags: &["--no-config", "--allow-differences"],
            expected_exit: Some(0),
            expected_stdout: "V\nNULL\n",
            expected_stderr_mention: "not_in_constant_set, not_in_nullable",
        },
        RunTestCase {
            description: "allowing ties keeps written keys, skips NULL strings and warns",
            files: &[],
            sql: "SELECT ARRAY_AGG(column1) WITHIN GROUP (ORDER BY column2 DESC) AS a, \
                  LISTAGG(column1, ',') WITHIN GROUP (ORDER BY column2) AS l \
                  FROM VALUES ('a',1),('b',3),(NULL,2)",
            flags: &["--no-config", "--allow-differences"],
            expected_exit: Some(0),
            expected_stdout: "A          L\n[\"b\",\"a\"]  a,b\n",
            expected_stderr_mention: "listagg_any_order: DuckDB can concatenate",
        },
        RunTestCase {
            description: "allowing all differences keeps Snowflake cancellation around a large FLOAT mean",
            files: &[],
            sql: "SELECT VARIANCE(x) AS v, VAR_POP(x) AS p, STDDEV(x) AS s, VARIANCE(-x) AS n \
                  FROM (SELECT column1::FLOAT AS x FROM VALUES \
                  (1000000001),(1000000002),(1000000003),(1000000004))",
            flags: &["--no-config", "--allow-differences"],
            expected_exit: Some(0),
            expected_stdout: "V    P    S    N\n0.0  0.0  0.0  0.0\n",
            expected_stderr_mention: "float_sum_order",
        },
        RunTestCase {
            description: "allowing FLOAT order keeps only complete covariance pairs",
            files: &[],
            sql: "SELECT COVAR_POP(column1::FLOAT, column2::FLOAT) AS c \
                  FROM VALUES (1,2),(3,6),(99,NULL),(NULL,10)",
            flags: &["--no-config", "--allow-differences"],
            expected_exit: Some(0),
            expected_stdout: "C\n2.0\n",
            expected_stderr_mention: "float_sum_any_order: DuckDB",
        },
        RunTestCase {
            description: "FLOAT order warns about changed rows even without verbose output",
            files: &[],
            sql: "SELECT AVG(column1::FLOAT) AS m FROM VALUES (1),(3)",
            flags: &["--no-config", "--allow-differences"],
            expected_exit: Some(0),
            expected_stdout: "M\n2.0\n",
            expected_stderr_mention: "a threshold comparison or HAVING filter can flip, and grouping or joining on a FLOAT total can change row counts",
        },
        RunTestCase {
            description: "list rows fill columns in order, and NUMBER(10,2) keeps its scale",
            files: &[SOURCES],
            sql: ORDERED,
            flags: &["--fixture", "orders=[[2, 3.5, \"b\"], [1, 1, null]]"],
            expected_exit: Some(0),
            expected_stdout: "ID  DOUBLED\n1   2.00\n2   7.00\n",
            expected_stderr_mention: "sqlbabel run: done, 2 rows\n",
        },
        RunTestCase {
            description: "an expected 2 equals the decimal 2.00, as DuckDB casts it to the result's type",
            files: &[SOURCES],
            sql: ORDERED,
            flags: &[
                "--fixture",
                "orders=[[2, 3.5, \"b\"], [1, 1, null]]",
                "--expect",
                "[[1, 2], [2, 7]]",
            ],
            expected_exit: Some(0),
            expected_stdout: "ID  DOUBLED\n1   2.00\n2   7.00\n",
            expected_stderr_mention: "sqlbabel run: done, 2 rows as expected\n",
        },
        RunTestCase {
            description: "an ordered query's rows must come in the expected order",
            files: &[SOURCES],
            sql: ORDERED,
            flags: &[
                "--fixture",
                "orders=[[2, 3.5, \"b\"], [1, 1, null]]",
                "--expect",
                "[[2, 7], [1, 2]]",
            ],
            expected_exit: Some(1),
            expected_stdout: "ID  DOUBLED\n1   2.00\n2   7.00\n",
            expected_stderr_mention: "  row 1: expected (2, 7.00)\n  row 1: got      (1, 2.00)\n",
        },
        RunTestCase {
            description: "an unordered query's rows match in any order, NULL equal to NULL",
            files: &[SOURCES],
            sql: UNORDERED,
            flags: &[
                "--fixture",
                "orders=[[2, 3.5, \"b\"], [1, 1, null]]",
                "--expect",
                "[[1, null], [2, \"b\"]]",
            ],
            expected_exit: Some(0),
            expected_stdout: "ID  note\n2   b\n1   NULL\n",
            expected_stderr_mention: "as expected",
        },
        RunTestCase {
            description: "object rows name columns ignoring case where it is unambiguous, a missing one NULL",
            files: &[SOURCES],
            sql: UNORDERED,
            flags: &[
                "--fixture",
                "raw.shop.orders=[{\"ID\": 1}, {\"id\": 2, \"note\": \"b\"}]",
                "--expect",
                "[{\"id\": 1}, {\"id\": 2, \"note\": \"c\"}]",
            ],
            expected_exit: Some(1),
            expected_stdout: "ID  note\n1   NULL\n2   b\n",
            expected_stderr_mention: "  missing    (2, c)\n  unexpected (2, b)\n",
        },
        RunTestCase {
            description: "a double-quoted key names a column exactly, an unquoted one folds to upper case",
            files: &[SOURCES],
            sql: UNORDERED,
            flags: &[
                "--fixture",
                "orders=[{\"\\\"note\\\"\": \"q\", \"id\": 5}]",
                "--expect",
                "[{\"ID\": 5, \"\\\"note\\\"\": \"q\"}]",
            ],
            expected_exit: Some(0),
            expected_stdout: "ID  note\n5   q\n",
            expected_stderr_mention: "done, 1 row as expected\n",
        },
        RunTestCase {
            description: "a CSV fixture's header names columns, and an empty field is NULL",
            files: &[SOURCES, ORDERS_CSV],
            sql: "SELECT id, amount, \"note\" FROM raw.shop.orders ORDER BY id",
            flags: &["--fixture", "orders=./data/orders.csv"],
            expected_exit: Some(0),
            expected_stdout: "ID  AMOUNT  note\n1   2.25    NULL\n2   7.50    late\n",
            expected_stderr_mention: "done, 2 rows",
        },
        RunTestCase {
            description: "a declared table without a fixture is empty",
            files: &[SOURCES],
            sql: "SELECT count(*) AS n FROM customers",
            flags: &[],
            expected_exit: Some(0),
            expected_stdout: "N\n0\n",
            expected_stderr_mention: "done, 1 row\n",
        },
        RunTestCase {
            description: "a fixture neither a list nor a path with a / is an error",
            files: &[SOURCES],
            sql: ORDERED,
            flags: &["--fixture", "orders=orders.csv"],
            expected_exit: Some(2),
            expected_stdout: "",
            expected_stderr_mention: "takes rows as a JSON list, or a path holding a /",
        },
        RunTestCase {
            description: "a fixture for a table no source declares is an error",
            files: &[SOURCES],
            sql: ORDERED,
            flags: &["--fixture", "payments=[]"],
            expected_exit: Some(2),
            expected_stdout: "",
            expected_stderr_mention: "no source of the project declares the table payments",
        },
        RunTestCase {
            description: "a refused query runs nothing and exits 1",
            files: &[SOURCES],
            sql: "SELECT missing FROM raw.shop.orders",
            flags: &[],
            expected_exit: Some(1),
            expected_stdout: "",
            expected_stderr_mention: "sqlbabel run: refused, 1 refusal",
        },
        RunTestCase {
            description: "more than one statement is an error",
            files: &[SOURCES],
            sql: "SELECT 1 AS a; SELECT 2 AS b",
            flags: &[],
            expected_exit: Some(2),
            expected_stdout: "",
            expected_stderr_mention: "run takes one query, and the input holds 2 statements",
        },
    ];
    for test_case in test_cases {
        let outcome = project_run(test_case.files, test_case.sql, test_case.flags);
        assert_eq!(
            (outcome.exit_code, outcome.stdout.as_str()),
            (test_case.expected_exit, test_case.expected_stdout),
            "{}: stderr {}",
            test_case.description,
            outcome.stderr
        );
        assert!(
            outcome.stderr.contains(test_case.expected_stderr_mention),
            "{}: stderr {}",
            test_case.description,
            outcome.stderr
        );
    }
}

#[test]
fn given_a_parquet_fixture_when_running_then_its_columns_fill_the_declared_table_by_name() {
    let test_cases = [
        ParquetRunTestCase {
            description: "columns in another order fill the columns of their names, the rest NULL",
            columns: "note VARCHAR, id INTEGER",
            rows: "('x', 3)",
            expected_exit: Some(0),
            expected_stdout: "ID  AMOUNT  note\n3   NULL    x\n",
        },
        ParquetRunTestCase {
            description: "a column the source does not declare is an error",
            columns: "id INTEGER, colour VARCHAR",
            rows: "(3, 'red')",
            expected_exit: Some(2),
            expected_stdout: "",
        },
    ];
    for test_case in test_cases {
        let outcome = parquet_run(
            &[SOURCES],
            (test_case.columns, test_case.rows),
            "SELECT id, amount, \"note\" FROM raw.shop.orders",
        );
        assert_eq!(
            (outcome.exit_code, outcome.stdout.as_str()),
            (test_case.expected_exit, test_case.expected_stdout),
            "{}: stderr {}",
            test_case.description,
            outcome.stderr
        );
    }
}

#[test]
fn given_half_open_periods_when_reading_then_touching_is_not_overlap() {
    let test_cases = [
        ValueTestCase {
            description: "a period spanning midnight retains the date and milliseconds on both bounds",
            sql: "SELECT PERIOD(TIMESTAMP_NTZ) '[2024-02-29 23:59:59, 2024-03-01 00:00:00)'::VARCHAR AS r",
            expected_value: "[2024-02-29 23:59:59.000, 2024-03-01 00:00:00.000)",
        },
        ValueTestCase {
            description: "a right endpoint is not contained",
            sql: "SELECT PERIOD_CONTAINS(PERIOD(DATE) '[2024-02-28, 2024-02-29)', DATE '2024-02-29')::VARCHAR AS r",
            expected_value: "false",
        },
        ValueTestCase {
            description: "adjacent periods have no intersection",
            sql: "SELECT (PERIOD_BEGIN(PERIOD_INTERSECT(PERIOD(DATE) '[2024-02-28, 2024-02-29)', PERIOD(DATE) '[2024-02-29, 2024-03-01)')) IS NULL)::VARCHAR AS r",
            expected_value: "true",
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
fn given_date_part_with_from_or_a_comma_when_converting_then_both_read_the_same_part() {
    let test_cases = [
        ValueTestCase {
            description: "DATE_PART with FROM reads the day",
            sql: "SELECT DATE_PART(day FROM '2024-03-17'::DATE)::VARCHAR AS part",
            expected_value: "17",
        },
        ValueTestCase {
            description: "DATE_PART with a comma reads the same day",
            sql: "SELECT DATE_PART(day, '2024-03-17'::DATE)::VARCHAR AS part",
            expected_value: "17",
        },
        ValueTestCase {
            description: "DATE_PART with FROM reads the month, not the day",
            sql: "SELECT DATE_PART(month FROM '2024-03-17'::DATE)::VARCHAR AS part",
            expected_value: "3",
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
