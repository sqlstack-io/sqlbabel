//! Converting SQLite's JSON functions: what each rule writes and what it refuses.

use crate::sqlite::analysis::main::analyze::analyze;
use crate::sqlite::conversion::models::StorageClass;
use crate::sqlite::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

const FIXTURE: &str = "WITH input(ordinal, j, p, n, r, s) AS (VALUES \
     (1, '{\"a\":1,\"b\":[1,2]}', '$.a', 7, 2.5, 'x'), \
     (2, '[5,{\"a\":3}]', '$[0]', -3, -0.125, 'y\"z'), \
     (3, NULL, NULL, NULL, NULL, NULL)) ";

#[test]
fn given_a_json_function_over_known_documents_when_converted_then_duckdb_sql_returns_what_sqlite_does()
 {
    let test_cases = [
        ConvertTestCase {
            description: "json_array of constants folds to SQLite's text",
            fixture: FIXTURE,
            query: "SELECT json_array(1, 2.5, 'x', NULL, json_array(3)) AS r FROM input",
            expected_select: "SELECT '[1,2.5,\"x\",null,[3]]' AS \"r\"",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "a real whose text has an exponent is written as SQLite prints it",
            fixture: FIXTURE,
            query: "SELECT json_array(1.7976931348623157e308) AS r FROM input",
            expected_select: "'[1.7976931348623157e+308]'",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "json_array concatenates each column's text, NULL as null",
            fixture: FIXTURE,
            query: "SELECT json_array(n, r, s) AS r FROM input",
            expected_select: "SELECT '[' || coalesce(CAST(\"n\" AS VARCHAR), 'null') || ',' || coalesce(CAST(\"r\" AS VARCHAR), 'null') || ',' || coalesce(to_json(\"s\"), 'null') || ']' AS \"r\"",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "text a JSON function returned goes into JSON as it is",
            fixture: FIXTURE,
            query: "SELECT json_object('k', json(j)) AS r FROM input",
            expected_select: "SELECT '{\"k\":' || coalesce(json(\"j\"), 'null') || '}' AS \"r\"",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "json_quote of NULL is the text null",
            fixture: FIXTURE,
            query: "SELECT json_quote(NULL) AS r FROM input",
            expected_select: "SELECT 'null' AS \"r\"",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "json_extract of integers casts DuckDB's JSON to BIGINT",
            fixture: FIXTURE,
            query: "SELECT json_extract(j, p) AS r FROM input",
            expected_select: "CAST(json_extract(\"j\", \"p\") AS BIGINT)",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "json_extract of a constant document and path folds",
            fixture: FIXTURE,
            query: "SELECT json_extract('{\"a\":[1,true]}', '$.a[1]') AS r FROM input",
            expected_select: "SELECT CAST(1 AS BIGINT) AS \"r\"",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "->> reads text through DuckDB's ->>",
            fixture: FIXTURE,
            query: "SELECT j ->> '$.b' AS r FROM input",
            expected_select: "\"j\" ->> '$.b'",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "-> with a label reads the member the label names",
            fixture: FIXTURE,
            query: "SELECT j -> 'a' AS r FROM input",
            expected_select: "\"j\" -> '$.a'",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "json_type of objects and arrays only lowers DuckDB's names",
            fixture: FIXTURE,
            query: "SELECT json_type(j) AS r FROM input",
            expected_select: "lower(json_type(\"j\"))",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "json_type names integers as SQLite does",
            fixture: FIXTURE,
            query: "SELECT json_type(j, p) AS r FROM input",
            expected_select: "CASE json_type(\"j\", \"p\") WHEN 'BIGINT' THEN 'integer' WHEN 'UBIGINT' THEN 'integer' END",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "json_valid is DuckDB's boolean stored as an integer",
            fixture: FIXTURE,
            query: "SELECT json_valid(j) AS r FROM input",
            expected_select: "CAST(json_valid(\"j\") AS BIGINT)",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "json_set writes a real as DuckDB's JSON, without an exponent",
            fixture: FIXTURE,
            query: "SELECT json_set(j, '$.a', r) AS r FROM input",
            expected_select: "json_set(\"j\", '$.a', coalesce(to_json(\"r\"), 'null'))",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "json_set rewrites DuckDB's exponent of a real as SQLite writes it",
            fixture: FIXTURE,
            query: "SELECT json_set(j, '$.a', 1.7976931348623157e308) AS r FROM input",
            expected_select: "replace(json_set(\"j\", '$.a', to_json(1.7976931348623157e308)), CAST(to_json(1.7976931348623157e308) AS VARCHAR), '1.7976931348623157e+308')",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "json_patch guards a NULL target, where DuckDB returns the patch",
            fixture: FIXTURE,
            query: "SELECT json_patch(j, '{\"c\":1}') AS r FROM input",
            expected_select: "CASE WHEN \"j\" IS NOT NULL THEN json_merge_patch(\"j\", '{\"c\":1}') END",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "json_group_array joins each row's JSON text, [] for no rows",
            fixture: FIXTURE,
            query: "SELECT json_group_array(n) AS r FROM input",
            expected_select: "coalesce('[' || string_agg(coalesce(CAST(\"n\" AS VARCHAR), 'null'), ',') || ']', '[]')",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "json_each reads the documents before it, each column as SQLite types it",
            fixture: "WITH input(ordinal, j) AS (VALUES (1, '[1,2]'), (2, '[3]')) ",
            query: "SELECT e.key, e.value, e.type FROM input, json_each(input.j) AS e",
            expected_select: "CROSS JOIN (SELECT CAST(key AS BIGINT) AS \"key\", CAST(value AS BIGINT) AS \"value\"",
            expected_classes: &[
                StorageClass::Integer,
                StorageClass::Integer,
                StorageClass::Text,
            ],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{}{}", test_case.fixture, test_case.query))
            .unwrap_or_else(|refusal| {
                panic!("{}: refused: {}", test_case.description, refusal.reason)
            });
        assert!(
            converted.sql.contains(test_case.expected_select),
            "{}: expected `{}` in {}",
            test_case.description,
            test_case.expected_select,
            converted.sql
        );
        let classes: Vec<StorageClass> =
            converted.columns.iter().map(|(_, class)| *class).collect();
        assert_eq!(
            classes, test_case.expected_classes,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_json_the_engines_read_or_write_differently_when_converted_then_the_refusal_names_its_construct()
 {
    let test_cases = [
        RefuseTestCase {
            description: "text that is not JSON, which SQLite reads as JSON5 or raises for",
            fixture: "WITH input(ordinal, j) AS (VALUES (1, '{a:1}')) ",
            statement: "SELECT json_extract(j, '$.a') AS r FROM input",
            expected_construct: "fn:JSON_EXTRACT",
        },
        RefuseTestCase {
            description: "a number DuckDB writes back otherwise, as 1.50 is written 1.5",
            fixture: "WITH input(ordinal, j) AS (VALUES (1, '[1.50]')) ",
            statement: "SELECT json(j) AS r FROM input",
            expected_construct: "fn:JSON",
        },
        RefuseTestCase {
            description: "a real whose text DuckDB writes otherwise",
            fixture: "WITH input(ordinal, r) AS (VALUES (1, 1e300)) ",
            statement: "SELECT json_array(r) AS r FROM input",
            expected_construct: "fn:JSON_ARRAY",
        },
        RefuseTestCase {
            description: "a control character the engines escape with differently cased letters",
            fixture: "WITH input(ordinal) AS (VALUES (1)) ",
            statement: "SELECT json_quote('a\u{1f}b') AS r FROM input",
            expected_construct: "fn:JSON_QUOTE",
        },
        RefuseTestCase {
            description: "values found of several storage classes",
            fixture: "WITH input(ordinal, j) AS (VALUES (1, '{\"a\":1}'), (2, '{\"a\":\"x\"}')) ",
            statement: "SELECT j ->> '$.a' AS r FROM input",
            expected_construct: "node:j_s_o_n_extract_scalar",
        },
        RefuseTestCase {
            description: "a json_valid text DuckDB accepts and SQLite does not: a trailing comma",
            fixture: "WITH input(ordinal, j) AS (VALUES (1, '[1,]')) ",
            statement: "SELECT json_valid(j) AS r FROM input",
            expected_construct: "fn:JSON_VALID",
        },
        RefuseTestCase {
            description: "a patch replacing a member, which DuckDB moves to the end",
            fixture: "WITH input(ordinal, j) AS (VALUES (1, '{\"a\":1,\"b\":2}')) ",
            statement: "SELECT json_patch(j, '{\"a\":3}') AS r FROM input",
            expected_construct: "fn:JSON_PATCH",
        },
        RefuseTestCase {
            description: "a NULL path of json_set, where SQLite keeps the document",
            fixture: "WITH input(ordinal, j) AS (VALUES (1, '{\"a\":1}')) ",
            statement: "SELECT json_set(j, NULL, 1) AS r FROM input",
            expected_construct: "fn:JSON_SET",
        },
        RefuseTestCase {
            description: "a real DuckDB writes without an exponent where SQLite writes one",
            fixture: "WITH input(ordinal, j) AS (VALUES (1, '{\"a\":1}')) ",
            statement: "SELECT json_set(j, '$.a', 1.5e20) AS r FROM input",
            expected_construct: "fn:JSON_SET",
        },
        RefuseTestCase {
            description: "->> of an object goes into JSON as a string, without the subtype json_extract gives it",
            fixture: "WITH input(ordinal, j) AS (VALUES (1, '{\"a\":[1]}'), (2, '{\"a\":[2]}')) ",
            statement: "SELECT json_array(json_extract(j, '$.a') || '') AS r FROM input",
            expected_construct: "fn:JSON_ARRAY",
        },
        RefuseTestCase {
            description: "json_each's id, which SQLite numbers by its binary layout",
            fixture: "WITH input(ordinal, j) AS (VALUES (1, '[1]')) ",
            statement: "SELECT e.id FROM input, json_each(j) AS e",
            expected_construct: "node:column",
        },
        RefuseTestCase {
            description: "json_group_array over a join, whose scan order no rule fixes",
            fixture: "WITH input(ordinal, n) AS (VALUES (1, 1), (2, 2)) ",
            statement: "SELECT json_group_array(a.n) AS r FROM input AS a, input AS b",
            expected_construct: "fn:JSON_GROUP_ARRAY",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze(&format!("{}{}", test_case.fixture, test_case.statement))
            .expect_err(test_case.description);
        assert_eq!(
            refusal
                .construct
                .map(|construct| construct.key())
                .as_deref(),
            Some(test_case.expected_construct),
            "{}",
            test_case.description
        );
    }
}
