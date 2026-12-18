use crate::duckdb::analysis::main::analyze::analyze;
use crate::duckdb::conversion::models::DuckdbOptions;
use crate::duckdb::conversion::tests::test_types::{
    ConvertTestCase, ListOrderTestCase, ListSizeTestCase, RefuseTestCase,
};

/// A list never NULL, a NULL list, a list of DOUBLEs, a BIGINT column named `e`, the name an element's alias would take, and text.
const FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, CAST([1, 2] AS INTEGER[]) AS l, CAST(NULL AS INTEGER[]) AS n, CAST([1.5] AS DOUBLE[]) AS d, CAST(2 AS BIGINT) AS e, CAST('a,b' AS VARCHAR) AS t) ";
/// The fixture as BigQuery SQL.
const BIGQUERY_FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, [1, 2] AS l, CAST(NULL AS ARRAY<INT64>) AS n, [1.5] AS d, 2 AS e, 'a,b' AS t) ";
/// The guard's raise where a returned list is NULL.
const NULL_LIST: &str =
    "ERROR('BigQuery returns a NULL array as an empty one, so a NULL list cannot be returned')";

#[test]
fn given_list_any_order_allowed_when_order_matters_then_only_unordered_calls_rely_on_it() {
    let options = DuckdbOptions {
        list_any_order: true,
        ..DuckdbOptions::default()
    };
    let test_cases = [
        ListOrderTestCase {
            description: "distinct exposes hash order",
            query: "list_distinct(l)",
            expected_unordered: true,
        },
        ListOrderTestCase {
            description: "intersection exposes hash order",
            query: "list_intersect(l, l)",
            expected_unordered: true,
        },
        ListOrderTestCase {
            description: "the explicit key fixes order",
            query: "list(ordinal ORDER BY ordinal)",
            expected_unordered: false,
        },
        ListOrderTestCase {
            description: "sorting hides hash order",
            query: "list_sort(list_distinct(l))",
            expected_unordered: false,
        },
    ];
    for test_case in test_cases {
        let sql = format!("{FIXTURE}SELECT {} AS r FROM input", test_case.query);
        let strict = analyze(&sql, DuckdbOptions::default());
        assert_eq!(
            strict.is_err(),
            test_case.expected_unordered,
            "{}",
            test_case.description
        );
        let converted = analyze(&sql, options)
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted
                .provenance
                .divergences
                .contains_key("list_any_order"),
            test_case.expected_unordered,
            "{}",
            test_case.description
        );
        assert!(
            strict.ok().is_none_or(|exact| exact.sql == converted.sql),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_duckdb_lists_when_converted_to_bigquery_then_they_keep_duckdbs_elements_order_and_nulls() {
    let null_transform = format!(
        "SELECT IF(n IS NULL, {NULL_LIST}, ARRAY(SELECT WITH(v AS e1 + 1, IF(v NOT BETWEEN -2147483648 AND 2147483647, ERROR('Integer Overflow in INT32 addition'), v)) FROM UNNEST(n) AS e1 WITH OFFSET AS o ORDER BY o)) AS r FROM input"
    );
    let null_column = format!("SELECT IFNULL(n, {NULL_LIST}) AS r FROM input");
    let nullable_zip = format!(
        "SELECT IFNULL(CASE WHEN FALSE THEN IF(IFNULL(ARRAY_LENGTH(l), 0) >= IFNULL(ARRAY_LENGTH(n), 0), ARRAY(SELECT (l[SAFE_OFFSET(o)], n[SAFE_OFFSET(o)]) FROM UNNEST(l) AS e1 WITH OFFSET AS o ORDER BY o), ARRAY(SELECT (l[SAFE_OFFSET(o)], n[SAFE_OFFSET(o)]) FROM UNNEST(n) AS e1 WITH OFFSET AS o ORDER BY o)) ELSE NULL END, {NULL_LIST}) AS r FROM input"
    );
    let test_cases = [
        ConvertTestCase {
            description: "a NULL branch cannot silently return an empty list of pairs",
            query: "SELECT CASE WHEN false THEN list_zip(l, n) ELSE NULL END AS r FROM input",
            expected_sql: nullable_zip.leak(),
        },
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
            description: "unseeded reduction uses the first element and retains nulls in the tail",
            query: "SELECT list_reduce(l, lambda a, b: a + b) AS r FROM input",
            expected_sql: "SELECT CAST(sqlbabel_reduce_add(ARRAY(SELECT CAST(e1 AS FLOAT64) FROM UNNEST(l) AS e1 WITH OFFSET AS o WHERE o > 0 ORDER BY o), CAST(l[OFFSET(0)] AS FLOAT64), TRUE) AS INT64) AS r FROM input",
        },
        ConvertTestCase {
            description: "seeded reduction includes the first double and starts from the seed",
            query: "SELECT reduce(d, lambda total, n: total + n, 100) AS r FROM input",
            expected_sql: "SELECT sqlbabel_reduce_add(ARRAY(SELECT CAST(e1 AS FLOAT64) FROM UNNEST(d) AS e1 WITH OFFSET AS o ORDER BY o), CAST(100 AS FLOAT64), FALSE) AS r FROM input",
        },
        ConvertTestCase {
            description: "list statistics skip nulls and retain offset order even when the element alias is taken",
            query: "SELECT list_stddev_samp(d) AS r, list_aggregate(l, 'sem') AS s FROM input",
            expected_sql: "SELECT sqlbabel_list_statistic(ARRAY(SELECT CAST(e1 AS FLOAT64) FROM UNNEST(d) AS e1 WITH OFFSET AS o WHERE e1 IS NOT NULL ORDER BY o), 'stddev_samp') AS r, sqlbabel_list_statistic(ARRAY(SELECT CAST(e1 AS FLOAT64) FROM UNNEST(l) AS e1 WITH OFFSET AS o WHERE e1 IS NOT NULL ORDER BY o), 'sem') AS s FROM input",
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
            description: "zipping pads to the longer input and preserves the order of nullable fields",
            query: "SELECT list_zip(l, n) AS r FROM input",
            expected_sql: "SELECT IF(IFNULL(ARRAY_LENGTH(l), 0) >= IFNULL(ARRAY_LENGTH(n), 0), ARRAY(SELECT (l[SAFE_OFFSET(o)], n[SAFE_OFFSET(o)]) FROM UNNEST(l) AS e1 WITH OFFSET AS o ORDER BY o), ARRAY(SELECT (l[SAFE_OFFSET(o)], n[SAFE_OFFSET(o)]) FROM UNNEST(n) AS e1 WITH OFFSET AS o ORDER BY o)) AS r FROM input",
        },
        ConvertTestCase {
            description: "truncating takes offsets from the shorter input",
            query: "SELECT list_zip(l, d, true) AS r FROM input",
            expected_sql: "SELECT IF(IFNULL(ARRAY_LENGTH(l), 0) <= IFNULL(ARRAY_LENGTH(d), 0), ARRAY(SELECT (l[SAFE_OFFSET(o)], d[SAFE_OFFSET(o)]) FROM UNNEST(l) AS e1 WITH OFFSET AS o ORDER BY o), ARRAY(SELECT (l[SAFE_OFFSET(o)], d[SAFE_OFFSET(o)]) FROM UNNEST(d) AS e1 WITH OFFSET AS o ORDER BY o)) AS r FROM input",
        },
        ConvertTestCase {
            description: "a NULL right column contributes no matches to the intersection",
            query: "SELECT length(list_intersect(l, n)) AS r FROM input",
            expected_sql: "SELECT ARRAY_LENGTH(ARRAY(SELECT DISTINCT e1 FROM UNNEST(l) AS e1 WHERE e1 IS NOT NULL AND EXISTS(SELECT 1 FROM UNNEST(n) AS f WHERE e1 = f))) AS r FROM input",
        },
        ConvertTestCase {
            description: "a known NULL right list gives an empty intersection",
            query: "SELECT length(list_intersect(l, NULL::INTEGER[])) AS r FROM input",
            expected_sql: "SELECT 0 AS r FROM input",
        },
        ConvertTestCase {
            description: "repeat length counts every element without generating positions",
            query: "SELECT length(repeat(l, e)) AS r FROM input",
            expected_sql: "SELECT ARRAY_LENGTH(l) * GREATEST(e, 0) AS r FROM input",
        },
        ConvertTestCase {
            description: "resize checks the size before a NULL list and treats a NULL size as zero",
            query: "SELECT length(list_resize(n, e)) AS r FROM input",
            expected_sql: "SELECT CASE WHEN e < 0 THEN ERROR('Conversion Error: list_resize cannot take a negative size') WHEN n IS NULL THEN NULL ELSE IFNULL(e, 0) END AS r FROM input",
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
        ConvertTestCase {
            description: "generate_series of constants folds its last value, as in FROM",
            query: "SELECT generate_series(1, 6, 2) AS r FROM input",
            expected_sql: "SELECT GENERATE_ARRAY(1, 5, 2) AS r FROM input",
        },
        ConvertTestCase {
            description: "range of a column ends a step's sign before its end, from 0",
            query: "SELECT range(e) AS r, range(5, e, -2) AS s FROM input",
            expected_sql: "SELECT GENERATE_ARRAY(0, e - 1) AS r, GENERATE_ARRAY(5, e + 1, -2) AS s FROM input",
        },
        ConvertTestCase {
            description: "generate_series of a column ends at its end",
            query: "SELECT generate_series(e, 4) AS r FROM input",
            expected_sql: "SELECT GENERATE_ARRAY(e, 4) AS r FROM input",
        },
        ConvertTestCase {
            description: "a range whose constant end is INT64's least, before which no value lies, is empty",
            query: "SELECT range(e, -9223372036854775808) AS r FROM input",
            expected_sql: "SELECT ARRAY<INT64>[] AS r FROM input",
        },
        ConvertTestCase {
            description: "a step of 0 returns an empty list, where BigQuery's GENERATE_ARRAY raises",
            query: "SELECT generate_series(e, 5, 0) AS r FROM input",
            expected_sql: "SELECT ARRAY<INT64>[] AS r FROM input",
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
fn given_nested_integer_lists_when_consumed_then_only_the_flat_values_reach_bigquery() {
    let test_cases = [
        ConvertTestCase {
            description: "recursive unnest consumes both levels",
            query: "unnest(a, recursive := true) AS v",
            expected_sql: "unnested AS v FROM t, UNNEST(a) AS unnested",
        },
        ConvertTestCase {
            description: "depth two consumes both levels",
            query: "unnest(a, max_depth := 2) AS v",
            expected_sql: "unnested AS v FROM t, UNNEST(a) AS unnested",
        },
        ConvertTestCase {
            description: "flatten keeps one list per row",
            query: "flatten(a) AS v",
            expected_sql: "a AS v FROM t",
        },
    ];
    let input = "WITH t AS (SELECT CAST([[1, 2], [], [3]] AS INTEGER[][]) AS a)";
    let flat = "WITH t AS (SELECT [1, 2, 3] AS a)";
    for test_case in test_cases {
        let sql = format!("{input} SELECT {} FROM t", test_case.query);
        let converted = analyze(&sql, DuckdbOptions::default()).expect(test_case.description);
        assert_eq!(
            converted.sql,
            format!("{flat} SELECT {}", test_case.expected_sql),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_constant_lists_when_normalized_then_outer_nulls_raise_and_inner_nulls_keep_their_positions()
 {
    let guarded = format!("WITH t AS (SELECT CAST(NULL AS ARRAY<INT64>) AS a) SELECT IFNULL(a, {NULL_LIST}) AS r FROM t").leak();
    let test_cases = [
        ConvertTestCase {
            description: "a NULL list stays NULL through flatten until the result guard",
            query: "WITH t AS (SELECT NULL::INTEGER[][] AS a) SELECT flatten(a) AS r FROM t",
            expected_sql: guarded,
        },
        ConvertTestCase {
            description: "flatten skips a NULL sublist but preserves a NULL element for BigQuery to reject",
            query: "WITH t AS (SELECT [[1, NULL], NULL]::INTEGER[][] AS a) SELECT flatten(a) AS r FROM t",
            expected_sql: "WITH t AS (SELECT [1, NULL] AS a) SELECT a AS r FROM t",
        },
        ConvertTestCase {
            description: "casting NULL text cannot yield an empty list",
            query: "WITH t AS (SELECT NULL::VARCHAR AS a) SELECT a::INTEGER[] AS r FROM t",
            expected_sql: guarded,
        },
        ConvertTestCase {
            description: "a signed integer survives a fixed-width text cast",
            query: "WITH t AS (SELECT '[0, -1, 7]'::VARCHAR AS a) SELECT a::INTEGER[3] AS r FROM t",
            expected_sql: "WITH t AS (SELECT [0, -1, 7] AS a) SELECT a AS r FROM t",
        },
        ConvertTestCase {
            description: "a separate scalar ordinal orders the rows",
            query: "WITH t AS (SELECT '[2]'::VARCHAR AS a, 1 AS ord UNION ALL SELECT '[1]'::VARCHAR, 2) SELECT a::INTEGER[] AS r FROM t ORDER BY ord",
            expected_sql: "WITH t AS (SELECT * FROM UNNEST([STRUCT([2] AS a, 1 AS ord), STRUCT([1], 2)])) SELECT a AS r FROM t ORDER BY ord",
        },
    ];
    for test_case in test_cases {
        let converted =
            analyze(test_case.query, DuckdbOptions::default()).expect(test_case.description);
        assert_eq!(
            converted.sql, test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_normalized_list_when_ordering_then_only_scalar_input_keys_are_supported() {
    let test_cases = [
        RefuseTestCase {
            description: "the alias resolves to the list even with different case",
            query: "R",
            expected_reason: "no rule converts a VARCHAR to INTEGER[]",
        },
        RefuseTestCase {
            description: "ALL includes the projected list",
            query: "ALL",
            expected_reason: "no rule converts a VARCHAR to INTEGER[]",
        },
    ];
    for test_case in test_cases {
        let sql = format!(
            "WITH t AS (SELECT '[2]'::VARCHAR AS a UNION ALL SELECT '[1]'::VARCHAR) SELECT a::INTEGER[] AS r FROM t ORDER BY {}",
            test_case.query
        );
        let refusal = analyze(&sql, DuckdbOptions::default()).expect_err(test_case.description);
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refusal.reason
        );
    }
}

#[test]
fn given_nested_lists_when_the_nested_value_escapes_then_conversion_refuses() {
    let test_cases = [
        RefuseTestCase {
            description: "depth one leaves the inner list",
            query: "unnest(a, max_depth := 1) AS v",
            expected_reason: "no array of arrays",
        },
        RefuseTestCase {
            description: "another projection still needs the original column",
            query: "flatten(a) AS v, a",
            expected_reason: "no array of arrays",
        },
    ];
    for test_case in test_cases {
        let sql = format!(
            "WITH t AS (SELECT CAST([[1], [3]] AS INTEGER[][]) AS a) SELECT {} FROM t",
            test_case.query
        );
        let refusal = analyze(&sql, DuckdbOptions::default()).expect_err(test_case.description);
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refusal.reason
        );
    }
}

#[test]
fn given_duckdb_lists_no_rule_proves_when_converted_then_they_are_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "an array of pairs has no BigQuery equality operator",
            query: "SELECT list_zip(l, n) = list_zip(l, n) AS v FROM input",
            expected_reason: "cannot compare arrays of pairs",
        },
        RefuseTestCase {
            description: "an alias cannot order an array of pairs",
            query: "SELECT list_zip(l, n) AS v FROM input ORDER BY v",
            expected_reason: "cannot order arrays of pairs",
        },
        RefuseTestCase {
            description: "a position cannot order an array of pairs",
            query: "SELECT l AS a, list_zip(l, n) AS v FROM input ORDER BY 2",
            expected_reason: "cannot order arrays of pairs",
        },
        RefuseTestCase {
            description: "ordering every output includes the list of pairs",
            query: "SELECT list_zip(l, n) AS v FROM input ORDER BY ALL",
            expected_reason: "cannot order arrays of pairs",
        },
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
            description: "list_reduce refuses a body that ignores its second parameter",
            query: "SELECT list_reduce(l, lambda a, b: a + a) AS r FROM input",
            expected_reason: "addition of the two lambda parameters",
        },
        RefuseTestCase {
            description: "a series whose step is known only when the query runs refuses, as DuckDB returns an empty list for a step of 0",
            query: "SELECT range(1, 5, e) AS r FROM input",
            expected_reason: "a step known only when the query runs",
        },
        RefuseTestCase {
            description: "text elements cannot be silently cast for a list statistic",
            query: "SELECT list_stddev_samp(['1', '2']) AS r FROM input",
            expected_reason: "ordered statistics require signed integers or DOUBLEs",
        },
        RefuseTestCase {
            description: "a series of DOUBLEs refuses",
            query: "SELECT range(1, d[1]) AS r FROM input",
            expected_reason: "DOUBLE argument",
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
            description: "a supplied fill must still be evaluated when only the length is read",
            query: "SELECT length(list_resize(l, e, 2)) AS r FROM input",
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
fn given_sequence_lengths_when_the_child_vector_could_overflow_then_keep_the_size_guard() {
    let test_cases = [
        ListSizeTestCase {
            description: "a resize beyond DuckDB's vector limit cannot return a scalar size",
            query: "WITH t AS (SELECT [1]::INTEGER[] AS a, 1099511627776::BIGINT AS n) SELECT length(list_resize(a,n)) AS r FROM t",
            expected_raise: true,
        },
        ListSizeTestCase {
            description: "repeat accounts for the list width as well as the count",
            query: "WITH t AS (SELECT [1,2]::INTEGER[] AS a, 68719476737::BIGINT AS n) SELECT length(repeat(a,n)) AS r FROM t",
            expected_raise: true,
        },
        ListSizeTestCase {
            description: "a count beyond GENERATE_ARRAY still fits a DuckDB vector",
            query: "WITH t AS (SELECT [1,2]::INTEGER[] AS a, 1048577::BIGINT AS n) SELECT length(repeat(a,n)) AS r FROM t",
            expected_raise: false,
        },
    ];
    for test_case in test_cases {
        let converted =
            analyze(test_case.query, DuckdbOptions::default()).expect(test_case.description);
        assert_eq!(
            converted.sql.contains("GENERATE_ARRAY"),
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
            description: "list entropy counts non-NULL keys only",
            query: "SELECT list_entropy(l) AS r FROM input",
            expected_sql: "SELECT (SELECT [0.0, 0.0, 1.0][OFFSET(COUNT(DISTINCT e1))] FROM UNNEST(l) AS e1) AS r FROM input",
        },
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
            description: "list_mode keeps the most frequent element, the earliest first seen among ties, as DuckDB reads the list in order",
            query: "SELECT list_mode(l) AS r FROM input",
            expected_sql: "SELECT (SELECT ARRAY_AGG(e1 ORDER BY o LIMIT 1)[OFFSET(0)] FROM UNNEST(l) AS e1 WITH OFFSET AS o WHERE e1 IS NOT NULL GROUP BY e1 ORDER BY COUNT(*) DESC, MIN(o) LIMIT 1) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_median of integers averages the two middle elements as DOUBLEs",
            query: "SELECT list_median(l) AS r FROM input",
            expected_sql: "SELECT (SELECT (CAST(ARRAY_AGG(e1 IGNORE NULLS ORDER BY e1)[SAFE_OFFSET(DIV(COUNT(e1) - 1, 2))] AS FLOAT64) + CAST(ARRAY_AGG(e1 IGNORE NULLS ORDER BY e1)[SAFE_OFFSET(DIV(COUNT(e1), 2))] AS FLOAT64)) / 2 FROM UNNEST(l) AS e1) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_median of DOUBLEs adds the halves of the two middle elements with NaN sorted last",
            query: "SELECT array_median(d) AS r FROM input",
            expected_sql: "SELECT (SELECT CASE WHEN ARRAY_AGG(e1 IGNORE NULLS ORDER BY IS_NAN(e1), e1)[SAFE_OFFSET(DIV(COUNT(e1) - 1, 2))] = 0 AND ARRAY_AGG(e1 IGNORE NULLS ORDER BY IS_NAN(e1), e1)[SAFE_OFFSET(DIV(COUNT(e1), 2))] = 0 AND MIN(IF(e1 = 0, IEEE_DIVIDE(1, e1), NULL)) <> MAX(IF(e1 = 0, IEEE_DIVIDE(1, e1), NULL)) THEN ERROR('DuckDB returns either signed zero where the median reaches a zero the values hold with both signs') WHEN COUNTIF(e1 <> 0 AND ABS(e1) < 4.450147717014403e-308) > 0 THEN ERROR('float_sum_order: BigQuery takes the median of these DOUBLE values as DuckDB does only where none lies between zero and 2^-1021, whose halves may round') ELSE ARRAY_AGG(e1 IGNORE NULLS ORDER BY IS_NAN(e1), e1)[SAFE_OFFSET(DIV(COUNT(e1) - 1, 2))] * 0.5 + ARRAY_AGG(e1 IGNORE NULLS ORDER BY IS_NAN(e1), e1)[SAFE_OFFSET(DIV(COUNT(e1), 2))] * 0.5 END FROM UNNEST(d) AS e1) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_mad of integers takes the median distance from the median in DOUBLEs, whose halves are exact",
            query: "SELECT list_mad(l) AS r FROM input",
            expected_sql: "SELECT (SELECT ARRAY_AGG(d1 IGNORE NULLS ORDER BY d1)[SAFE_OFFSET(DIV(COUNT(d1) - 1, 2))] * 0.5 + ARRAY_AGG(d1 IGNORE NULLS ORDER BY d1)[SAFE_OFFSET(DIV(COUNT(d1), 2))] * 0.5 FROM (SELECT ABS(e1 - (SELECT CAST(ARRAY_AGG(m IGNORE NULLS ORDER BY m)[SAFE_OFFSET(DIV(COUNT(m) - 1, 2))] AS FLOAT64) * 0.5 + CAST(ARRAY_AGG(m IGNORE NULLS ORDER BY m)[SAFE_OFFSET(DIV(COUNT(m), 2))] AS FLOAT64) * 0.5 FROM UNNEST(l) AS m)) AS d1 FROM UNNEST(l) AS e1)) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_mad of DOUBLEs raises where a value or distance lies so near zero that its half may round",
            query: "SELECT list_mad(d) AS r FROM input",
            expected_sql: "SELECT (SELECT IF(COUNTIF(d1 <> 0 AND d1 < 4.450147717014403e-308 OR v <> 0 AND ABS(v) < 4.450147717014403e-308) > 0, ERROR('float_sum_order: BigQuery takes the median distance of these DOUBLE values as DuckDB does only where no value or distance lies between zero and 2^-1021, whose halves may round'), ARRAY_AGG(d1 IGNORE NULLS ORDER BY IS_NAN(d1), d1)[SAFE_OFFSET(DIV(COUNT(d1) - 1, 2))] * 0.5 + ARRAY_AGG(d1 IGNORE NULLS ORDER BY IS_NAN(d1), d1)[SAFE_OFFSET(DIV(COUNT(d1), 2))] * 0.5) FROM (SELECT ABS(e1 - (SELECT ARRAY_AGG(m IGNORE NULLS ORDER BY IS_NAN(m), m)[SAFE_OFFSET(DIV(COUNT(m) - 1, 2))] * 0.5 + ARRAY_AGG(m IGNORE NULLS ORDER BY IS_NAN(m), m)[SAFE_OFFSET(DIV(COUNT(m), 2))] * 0.5 FROM UNNEST(d) AS m)) AS d1, e1 AS v FROM UNNEST(d) AS e1)) AS r FROM input",
        },
        ConvertTestCase {
            description: "array_bit_xor is BigQuery's BIT_XOR",
            query: "SELECT array_bit_xor(l) AS r FROM input",
            expected_sql: "SELECT (SELECT BIT_XOR(e1) FROM UNNEST(l) AS e1) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_max of DOUBLEs orders NaN above every number and keeps the last of -0.0 and 0.0, as DuckDB does",
            query: "SELECT list_max(d) AS r FROM input",
            expected_sql: "SELECT (SELECT e1 FROM UNNEST(d) AS e1 WITH OFFSET AS o WHERE e1 IS NOT NULL ORDER BY IS_NAN(e1) DESC, e1 DESC, o DESC LIMIT 1) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_min of DOUBLEs skips NaN unless every element is NaN, and keeps the last of -0.0 and 0.0",
            query: "SELECT list_min(d) AS r FROM input",
            expected_sql: "SELECT (SELECT e1 FROM UNNEST(d) AS e1 WITH OFFSET AS o WHERE e1 IS NOT NULL ORDER BY IS_NAN(e1), e1, o DESC LIMIT 1) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_aggregate's string_agg joins the elements as text with its separator, as list_string_agg joins them with a comma",
            query: "SELECT list_aggregate(l, 'string_agg', '-') AS r, list_aggregate(l, 'string_agg') AS s FROM input",
            expected_sql: "SELECT (SELECT STRING_AGG(e1, '-' ORDER BY o) FROM UNNEST(ARRAY(SELECT CAST(e1 AS STRING) FROM UNNEST(l) AS e1 WITH OFFSET AS o ORDER BY o)) AS e1 WITH OFFSET AS o) AS r, (SELECT STRING_AGG(e1, ',' ORDER BY o) FROM UNNEST(ARRAY(SELECT CAST(e1 AS STRING) FROM UNNEST(l) AS e1 WITH OFFSET AS o ORDER BY o)) AS e1 WITH OFFSET AS o) AS s FROM input",
        },
        ConvertTestCase {
            description: "list_sum of DOUBLEs adds only where every order of addition is exact",
            query: "SELECT list_sum(d) AS r FROM input",
            expected_sql: "SELECT (SELECT IF(COUNTIF(e1 * 65536 <> TRUNC(e1 * 65536)) = 0 AND IFNULL(SUM(ABS(e1)), 0) < 137438953472, SUM(e1), ERROR('float_sum_order: BigQuery sums these DOUBLE elements as DuckDB does only where each is a whole multiple of 2^-16 and their absolute sum stays below 2^37')) FROM UNNEST(d) AS e1) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_avg of DOUBLEs divides that exact sum by the count, as DuckDB does",
            query: "SELECT list_avg(d) AS r FROM input",
            expected_sql: "SELECT (SELECT IF(COUNTIF(e1 * 65536 <> TRUNC(e1 * 65536)) = 0 AND IFNULL(SUM(ABS(e1)), 0) < 137438953472, SUM(e1) / COUNT(e1), ERROR('float_sum_order: BigQuery sums these DOUBLE elements as DuckDB does only where each is a whole multiple of 2^-16 and their absolute sum stays below 2^37')) FROM UNNEST(d) AS e1) AS r FROM input",
        },
        ConvertTestCase {
            description: "list_avg of integers divides once only where DuckDB's second rounding cannot change the quotient",
            query: "SELECT list_avg(l) AS r FROM input",
            expected_sql: "SELECT (SELECT IF(COUNT(e1) < 2048 AND IFNULL(ABS(SUM(e1)), 0) < 9007199254740992, SUM(e1) / COUNT(e1), ERROR('average_rounding_raise: BigQuery divides the sum of an integer list by its count as DuckDB does only for fewer than 2,048 elements summing below 2^53')) FROM UNNEST(l) AS e1) AS r FROM input",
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
            description: "a computed list can have unequal frequencies",
            query: "SELECT list_entropy(list_append(l, 1)) AS r FROM input",
            expected_reason: "uniform frequencies",
        },
        RefuseTestCase {
            description: "list_aggregate of an aggregate no rule converts",
            query: "SELECT list_aggregate(l, 'histogram') AS r FROM input",
            expected_reason: "named in known text",
        },
        RefuseTestCase {
            description: "list_aggregate given arguments for an aggregate that takes none",
            query: "SELECT list_aggregate(l, 'max', 1) AS r FROM input",
            expected_reason: "further arguments",
        },
        RefuseTestCase {
            description: "string_agg with a separator from a column",
            query: "SELECT list_aggregate(l, 'string_agg', t) AS r FROM input",
            expected_reason: "separator other than known text",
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
