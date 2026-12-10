use crate::duckdb::analysis::main::analyze::analyze;
use crate::duckdb::conversion::models::DuckdbOptions;
use crate::duckdb::conversion::tests::test_types::{
    ConvertTestCase, ListSizeTestCase, RefuseTestCase,
};

/// A list never NULL, a NULL list, a list of DOUBLEs, a BIGINT column named `e`, the name an element's alias would take, and text.
const FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, CAST([1, 2] AS INTEGER[]) AS l, CAST(NULL AS INTEGER[]) AS n, CAST([1.5] AS DOUBLE[]) AS d, CAST(2 AS BIGINT) AS e, CAST('a,b' AS VARCHAR) AS t) ";
/// The fixture as BigQuery SQL.
const BIGQUERY_FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, [1, 2] AS l, CAST(NULL AS ARRAY<INT64>) AS n, [1.5] AS d, 2 AS e, 'a,b' AS t) ";
/// The guard's raise where a returned list is NULL.
const NULL_LIST: &str =
    "ERROR('BigQuery returns a NULL array as an empty one, so a NULL list cannot be returned')";

#[test]
fn given_duckdb_lists_when_converted_to_bigquery_then_they_keep_duckdbs_elements_order_and_nulls() {
    let null_transform = format!(
        "SELECT IF(n IS NULL, {NULL_LIST}, ARRAY(SELECT WITH(v AS e1 + 1, IF(v NOT BETWEEN -2147483648 AND 2147483647, ERROR('Integer Overflow in INT32 addition'), v)) FROM UNNEST(n) AS e1 WITH OFFSET AS o ORDER BY o)) AS r FROM input"
    );
    let null_column = format!("SELECT IFNULL(n, {NULL_LIST}) AS r FROM input");
    let test_cases = [
        ConvertTestCase {
            description: "a list the fixture never leaves NULL returns with no guard",
            query: "SELECT l AS r FROM input",
            expected_sql: "SELECT l AS r FROM input",
        },
        ConvertTestCase {
            description: "a list that may be NULL raises where it is, as BigQuery returns a NULL array as []",
            query: "SELECT n AS r FROM input",
            expected_sql: null_column.leak(),
        },
        ConvertTestCase {
            description: "a transform of a list that may be NULL raises in the IF that keeps it NULL",
            query: "SELECT list_transform(n, lambda x: x + 1) AS r FROM input",
            expected_sql: null_transform.leak(),
        },
        ConvertTestCase {
            description: "a lambda parameter hides the column of its name, and the element's alias hides no column",
            query: "SELECT list_transform(l, lambda e: e > 1) AS r FROM input",
            expected_sql: "SELECT ARRAY(SELECT e1 > 1 FROM UNNEST(l) AS e1 WITH OFFSET AS o ORDER BY o) AS r FROM input",
        },
        ConvertTestCase {
            description: "a comprehension's index counts from 1 and its filter keeps the list's order",
            query: "SELECT [x + i FOR x, i IN l IF x > 1] AS r FROM input",
            expected_sql: "SELECT ARRAY(SELECT e1 + (o + 1) FROM UNNEST(l) AS e1 WITH OFFSET AS o WHERE e1 > 1 ORDER BY o) AS r FROM input",
        },
        ConvertTestCase {
            description: "a negative subscript counts from the end, NULL past the start",
            query: "SELECT l[-1] AS r FROM input",
            expected_sql: "SELECT l[SAFE_OFFSET(ARRAY_LENGTH(l) - 1)] AS r FROM input",
        },
        ConvertTestCase {
            description: "a slice's 1-based inclusive bounds become 0-based offsets",
            query: "SELECT l[2:3] AS r FROM input",
            expected_sql: "SELECT ARRAY_SLICE(l, 1, 2) AS r FROM input",
        },
        ConvertTestCase {
            description: "array_slice and list_slice of text stay the text page's substring",
            query: "SELECT array_slice(t, 2, 3) AS r, list_slice(t, 2, 3) AS s FROM input",
            expected_sql: "SELECT SUBSTR(t, 2, 2) AS r, SUBSTR(t, 2, 2) AS s FROM input",
        },
        ConvertTestCase {
            description: "list_append reads a NULL list as empty, as DuckDB does",
            query: "SELECT list_append(n, 3) AS r FROM input",
            expected_sql: "SELECT ARRAY_CONCAT(IFNULL(n, ARRAY<INT64>[]), [3]) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_position of NULL finds a NULL element",
            query: "SELECT list_position(l, NULL) AS r FROM input",
            expected_sql: "SELECT (SELECT MIN(o) + 1 FROM UNNEST(l) AS e1 WITH OFFSET AS o WHERE e1 IS NULL) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_has_all of DOUBLEs reads NaN as equal to NaN with equalities BigQuery can join on",
            query: "SELECT list_has_all(d, d) AS r FROM input",
            expected_sql: "SELECT NOT EXISTS(SELECT 1 FROM UNNEST(d) AS f WHERE f IS NOT NULL AND NOT EXISTS(SELECT 1 FROM UNNEST(d) AS e1 WHERE IS_NAN(e1) = IS_NAN(f) AND IF(IS_NAN(e1), 0, e1) = IF(IS_NAN(f), 0, f))) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_sort of DOUBLEs sorts NaN above every number and NULL last",
            query: "SELECT list_sort(d) AS r FROM input",
            expected_sql: "SELECT ARRAY(SELECT e1 FROM UNNEST(d) AS e1 ORDER BY IS_NAN(e1) NULLS LAST, e1 NULLS LAST) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_distinct converts where a sort hides the order DuckDB's hash leaves",
            query: "SELECT list_sort(list_distinct(l)) AS r FROM input",
            expected_sql: "SELECT ARRAY(SELECT e1 FROM UNNEST(ARRAY(SELECT DISTINCT e1 FROM UNNEST(l) AS e1 WHERE e1 IS NOT NULL)) AS e1 ORDER BY e1 NULLS LAST) AS r FROM input",
        },
        ConvertTestCase {
            description: "a regex split of a column raises where the text holds the NUL it splits at",
            query: "SELECT string_split_regex(t, '[,-]') AS r FROM input",
            expected_sql: "SELECT IF(STRPOS(t, '\\u0000') > 0, ERROR('BigQuery splits text by a regular expression here only where the text holds no NUL character, and this text holds one'), SPLIT(REGEXP_REPLACE(t, '[,-]', '\\u0000'), '\\u0000')) AS r FROM input",
        },
        ConvertTestCase {
            description: "a regex split of a literal holding no NUL folds its guard away and keeps empty pieces at both ends",
            query: "SELECT regexp_split_to_array(',a,', ',') AS r FROM input",
            expected_sql: "SELECT SPLIT(REGEXP_REPLACE(',a,', ',', '\\u0000'), '\\u0000') AS r FROM input",
        },
        ConvertTestCase {
            description: "a regex split of a literal holding a NUL folds to the raise",
            query: "SELECT string_split_regex(chr(0) || 'a', ',') AS r FROM input",
            expected_sql: "SELECT ERROR('BigQuery splits text by a regular expression here only where the text holds no NUL character, and this text holds one') AS r FROM input",
        },
        ConvertTestCase {
            description: "list_resize to a size known within GENERATE_ARRAY's limit builds the list with no raise",
            query: "SELECT list_resize(l, 3) AS r FROM input",
            expected_sql: "SELECT ARRAY(SELECT l[SAFE_OFFSET(o)] FROM UNNEST(GENERATE_ARRAY(0, 2)) AS o ORDER BY o) AS r FROM input",
        },
        ConvertTestCase {
            description: "a literal of a DECIMAL and an integer widens both to one DECIMAL",
            query: "SELECT [1.5, 2] AS r FROM input",
            expected_sql: "SELECT [NUMERIC '1.5', NUMERIC '2.0'] AS r FROM input",
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: refused: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted.sql,
            format!("{BIGQUERY_FIXTURE}{}", test_case.expected_sql),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_duckdb_lists_no_rule_proves_when_converted_then_they_are_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "a bare list_distinct refuses, as DuckDB's order follows its hash table",
            query: "SELECT list_distinct(l) AS r FROM input",
            expected_reason: "Does not preserve the original order",
        },
        RefuseTestCase {
            description: "a list of lists refuses, as BigQuery holds no array of arrays",
            query: "SELECT [[1], [2]] AS r FROM input",
            expected_reason: "no array of arrays",
        },
        RefuseTestCase {
            description: "a slice ending below -1 refuses, where BigQuery keeps the first element of a short list",
            query: "SELECT l[1:-2] AS r FROM input",
            expected_reason: "an end below -1",
        },
        RefuseTestCase {
            description: "regexp_extract_all of a pattern that may match empty text refuses",
            query: "SELECT regexp_extract_all('abc', 'x*') AS r FROM input",
            expected_reason: "may match empty text",
        },
        RefuseTestCase {
            description: "regexp_extract_all of an optional group refuses, as DuckDB gives NULL where BigQuery gives ''",
            query: "SELECT regexp_extract_all('ab', '(x)?b', 1) AS r FROM input",
            expected_reason: "take no part in a match",
        },
        RefuseTestCase {
            description: "a regex split by a pattern that may match empty text refuses",
            query: "SELECT string_split_regex('a,b', ',*') AS r FROM input",
            expected_reason: "may match empty text",
        },
        RefuseTestCase {
            description: "list_reduce refuses, as BigQuery has no fold",
            query: "SELECT list_reduce(l, lambda a, b: a + b) AS r FROM input",
            expected_reason: "no fold",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .expect_err(test_case.description);
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refusal.reason
        );
    }
}

#[test]
fn given_duckdb_list_sizes_when_converted_then_only_sizes_past_generate_arrays_limit_record_the_raise()
 {
    let test_cases = [
        ListSizeTestCase {
            description: "a size known within the limit",
            query: "SELECT list_resize(l, 3) AS r FROM input",
            expected_raise: false,
        },
        ListSizeTestCase {
            description: "a count known past the limit",
            query: "SELECT repeat([1], 2000000) AS r FROM input",
            expected_raise: true,
        },
        ListSizeTestCase {
            description: "a size read from a column",
            query: "SELECT list_resize(l, e) AS r FROM input",
            expected_raise: true,
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: refused: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted
                .provenance
                .divergences
                .contains_key("list_size_raise"),
            test_case.expected_raise,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_duckdb_list_aggregates_when_converted_then_each_aggregates_the_unnested_elements() {
    let test_cases = [
        ConvertTestCase {
            description: "list_sum adds the non-NULL elements, NULL for an empty or NULL list",
            query: "SELECT list_sum(n) AS r FROM input",
            expected_sql: "SELECT (SELECT SUM(e1) FROM UNNEST(n) AS e1) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_count of a list that may be NULL stays NULL for it, as COUNT of no rows is 0",
            query: "SELECT list_count(n) AS r FROM input",
            expected_sql: "SELECT IF(n IS NULL, NULL, (SELECT COUNT(e1) FROM UNNEST(n) AS e1)) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_count of a list never NULL needs no guard",
            query: "SELECT list_count(l) AS r FROM input",
            expected_sql: "SELECT (SELECT COUNT(e1) FROM UNNEST(l) AS e1) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_aggregate with a known name is that aggregate",
            query: "SELECT list_aggregate(l, 'max') AS r FROM input",
            expected_sql: "SELECT (SELECT MAX(e1) FROM UNNEST(l) AS e1) AS r FROM input",
        },
        ConvertTestCase {
            description: "array_bit_xor is BigQuery's BIT_XOR",
            query: "SELECT array_bit_xor(l) AS r FROM input",
            expected_sql: "SELECT (SELECT BIT_XOR(e1) FROM UNNEST(l) AS e1) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_max of DOUBLEs returns NaN where any is, as BigQuery's MAX does",
            query: "SELECT list_max(d) AS r FROM input",
            expected_sql: "SELECT (SELECT MAX(e1) FROM UNNEST(d) AS e1) AS r FROM input",
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: refused: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted.sql,
            format!("{BIGQUERY_FIXTURE}{}", test_case.expected_sql),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_duckdb_list_aggregates_no_rule_proves_when_converted_then_they_are_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "list_min of DOUBLEs skips NaN, which BigQuery's MIN returns",
            query: "SELECT list_min(d) AS r FROM input",
            expected_reason: "skips NaN",
        },
        RefuseTestCase {
            description: "a sum of DOUBLEs may round otherwise in another order",
            query: "SELECT list_sum(d) AS r FROM input",
            expected_reason: "another order",
        },
        RefuseTestCase {
            description: "list_aggregate of an aggregate no rule converts",
            query: "SELECT list_aggregate(l, 'median') AS r FROM input",
            expected_reason: "named in known text",
        },
        RefuseTestCase {
            description: "list_aggregate given the aggregate's own arguments",
            query: "SELECT list_aggregate(l, 'string_agg', '-') AS r FROM input",
            expected_reason: "further arguments",
        },
        RefuseTestCase {
            description: "list_bool_and of integers",
            query: "SELECT list_bool_and(l) AS r FROM input",
            expected_reason: "no rule converts bool_and over",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .expect_err(test_case.description);
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refusal.reason
        );
    }
}
