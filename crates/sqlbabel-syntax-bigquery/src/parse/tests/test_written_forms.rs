//! BigQuery literals written raw, as adjacent pieces or plain: each form keeps its own tree.

use serde_json::Value;

use crate::parse::main::parse::parse;
use crate::parse::tests::helpers::verdict;
use crate::parse::tests::test_types::{
    DistinctTreesTestCase, ExpectedVerdict, OptionalValueTestCase, VerdictTestCase,
};

#[test]
fn given_a_literal_written_in_different_ways_when_parsing_then_each_tree_keeps_what_was_written() {
    let test_cases = [
        DistinctTreesTestCase {
            description: "bytes as one piece, as adjacent pieces and raw",
            texts: &["SELECT b'ab'", "SELECT b'a' b'b'", "SELECT rb'ab'"],
            expected_distinct: 3,
        },
        DistinctTreesTestCase {
            description: "a DATE of a plain, a raw and an adjacent string",
            texts: &[
                "SELECT DATE '2020-01-01'",
                "SELECT DATE r'2020-01-01'",
                "SELECT DATE '2020-' '01-01'",
            ],
            expected_distinct: 3,
        },
        DistinctTreesTestCase {
            description: "a TIMESTAMP of a plain, a raw and an adjacent string",
            texts: &[
                "SELECT TIMESTAMP '2020-01-01 00:00:00'",
                "SELECT TIMESTAMP r'2020-01-01 00:00:00'",
                "SELECT TIMESTAMP '2020-01-01' ' 00:00:00'",
            ],
            expected_distinct: 3,
        },
        DistinctTreesTestCase {
            description: "a JSON and a NUMERIC of a plain, a raw and an adjacent string",
            texts: &[
                "SELECT JSON '{}'",
                "SELECT JSON r'{}'",
                "SELECT JSON '{' '}'",
                "SELECT NUMERIC '1'",
                "SELECT NUMERIC r'1'",
                "SELECT NUMERIC '1' '0'",
            ],
            expected_distinct: 6,
        },
        DistinctTreesTestCase {
            description: "a grantee as a plain, a raw and an adjacent string",
            texts: &[
                "GRANT `roles/viewer` ON TABLE d.t TO 'user:a@example.com'",
                "GRANT `roles/viewer` ON TABLE d.t TO r'user:a@example.com'",
                "GRANT `roles/viewer` ON TABLE d.t TO 'user:a@' 'example.com'",
            ],
            expected_distinct: 3,
        },
    ];
    for test_case in test_cases {
        let trees: Vec<_> = test_case
            .texts
            .iter()
            .map(|text| parse(text).map(|parsed| parsed.statements))
            .collect();
        assert!(
            trees.iter().all(Result::is_ok),
            "{}: every form parses",
            test_case.description
        );
        let distinct: usize = trees
            .iter()
            .enumerate()
            .filter(|(index, current)| !trees[..*index].contains(current))
            .count();
        assert_eq!(
            distinct, test_case.expected_distinct,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_optional_keyword_or_quoting_when_parsing_then_the_tree_tells_the_spellings_apart() {
    let test_cases = [
        DistinctTreesTestCase {
            description: "an array with and without the ARRAY keyword",
            texts: &["SELECT [1]", "SELECT ARRAY[1]"],
            expected_distinct: 2,
        },
        DistinctTreesTestCase {
            description: "a named parameter, backquoted or not, and a colon parameter",
            texts: &["SELECT @`p`", "SELECT @p", "SELECT :p"],
            expected_distinct: 3,
        },
        DistinctTreesTestCase {
            description: "a system variable, backquoted or not, and a parameter of the same name",
            texts: &[
                "SELECT @@`time_zone`",
                "SELECT @@time_zone",
                "SELECT @time_zone",
            ],
            expected_distinct: 3,
        },
        DistinctTreesTestCase {
            description: "IS DISTINCT FROM and NOT of IS NOT DISTINCT FROM",
            texts: &[
                "SELECT 1 IS DISTINCT FROM 2",
                "SELECT NOT 1 IS NOT DISTINCT FROM 2",
            ],
            expected_distinct: 2,
        },
        DistinctTreesTestCase {
            description: "MATCH_RECOGNIZE with an empty OPTIONS and without it",
            texts: &[
                "SELECT * FROM t MATCH_RECOGNIZE (ORDER BY c MEASURES 1 AS m PATTERN (a) DEFINE a AS TRUE OPTIONS ())",
                "SELECT * FROM t MATCH_RECOGNIZE (ORDER BY c MEASURES 1 AS m PATTERN (a) DEFINE a AS TRUE)",
            ],
            expected_distinct: 2,
        },
        DistinctTreesTestCase {
            description: "a PIVOT and an UNPIVOT alias with and without AS",
            texts: &[
                "FROM t |> PIVOT (COUNT(*) FOR c IN (1)) AS p",
                "FROM t |> PIVOT (COUNT(*) FOR c IN (1)) p",
                "FROM t |> UNPIVOT (v FOR n IN (a, b)) AS u",
                "FROM t |> UNPIVOT (v FOR n IN (a, b)) u",
            ],
            expected_distinct: 4,
        },
        DistinctTreesTestCase {
            description: "a graph ORDER BY direction spelled short and long",
            texts: &[
                "GRAPH g MATCH (n) ORDER BY n.c ASC LIMIT 1 RETURN n.c AS a",
                "GRAPH g MATCH (n) ORDER BY n.c ASCENDING LIMIT 1 RETURN n.c AS a",
                "GRAPH g MATCH (n) ORDER BY n.c DESC LIMIT 1 RETURN n.c AS a",
                "GRAPH g MATCH (n) ORDER BY n.c DESCENDING LIMIT 1 RETURN n.c AS a",
            ],
            expected_distinct: 4,
        },
        DistinctTreesTestCase {
            description: "a graph label condition spelled IS and :",
            texts: &[
                "GRAPH g MATCH (n IS t1) RETURN n.c AS a",
                "GRAPH g MATCH (n : t1) RETURN n.c AS a",
                "GRAPH g MATCH -[e IS t1]-> RETURN e.c AS a",
                "GRAPH g MATCH -[e : t1]-> RETURN e.c AS a",
                "SELECT * FROM GRAPH_TABLE ( g MATCH (n IS t1) COLUMNS (n.c AS a) )",
                "SELECT * FROM GRAPH_TABLE ( g MATCH (n : t1) COLUMNS (n.c AS a) )",
            ],
            expected_distinct: 6,
        },
        DistinctTreesTestCase {
            description: "a graph label expression with and without grouping parentheses",
            texts: &[
                "GRAPH g MATCH (n : t1 | t2 & t3) RETURN n.c AS a",
                "GRAPH g MATCH (n : (t1 | t2) & t3) RETURN n.c AS a",
                "GRAPH g MATCH (n : t1 | (t2 & t3)) RETURN n.c AS a",
                "GRAPH g MATCH (n : ((t1 | t2)) & t3) RETURN n.c AS a",
                "GRAPH g MATCH (n) WHERE n IS LABELED (t1 | t2) RETURN n.c AS a",
                "GRAPH g MATCH (n) WHERE n IS LABELED t1 | t2 RETURN n.c AS a",
                "GRAPH g MATCH (n) WHERE n IS LABELED ( t1 ) RETURN n.c AS a",
                "GRAPH g MATCH (n) WHERE n IS LABELED t1 RETURN n.c AS a",
                "GRAPH g MATCH (n : ( t1 )) RETURN n.c AS a",
                "GRAPH g MATCH (n : t1) RETURN n.c AS a",
            ],
            expected_distinct: 10,
        },
        DistinctTreesTestCase {
            description: "a pipe RENAME pair with and without AS",
            texts: &["FROM t |> RENAME a AS b", "FROM t |> RENAME a b"],
            expected_distinct: 2,
        },
        DistinctTreesTestCase {
            description: "a table named by a string, by a backquoted name and by a bare name",
            texts: &[
                "SELECT * FROM 'v1'",
                "SELECT * FROM `v1`",
                "SELECT * FROM v1",
                "MERGE d.t USING 'v1' ON TRUE WHEN MATCHED THEN DELETE",
                "MERGE d.t USING `v1` ON TRUE WHEN MATCHED THEN DELETE",
            ],
            expected_distinct: 5,
        },
        DistinctTreesTestCase {
            description: "a field named by a reserved word, bare and backquoted",
            texts: &["SELECT (1).SELECT", "SELECT (1).`SELECT`"],
            expected_distinct: 2,
        },
        DistinctTreesTestCase {
            description: "a type name, a struct field and a TABLE column, each backquoted and not",
            texts: &[
                "SELECT CAST(NULL AS `t`)",
                "SELECT CAST(NULL AS t)",
                "SELECT CAST(NULL AS STRUCT<`a` INT64>)",
                "SELECT CAST(NULL AS STRUCT<a INT64>)",
                "CREATE TABLE FUNCTION d.f () RETURNS TABLE<`a` INT64> AS SELECT 1",
                "CREATE TABLE FUNCTION d.f () RETURNS TABLE<a INT64> AS SELECT 1",
            ],
            expected_distinct: 6,
        },
        DistinctTreesTestCase {
            description: "a column's PRIMARY KEY and REFERENCES with and without NOT ENFORCED",
            texts: &[
                "CREATE TABLE d.t (c INT64 PRIMARY KEY NOT ENFORCED)",
                "CREATE TABLE d.t (c INT64 PRIMARY KEY)",
                "CREATE TABLE d.t (c INT64 REFERENCES d.u (c) NOT ENFORCED)",
                "CREATE TABLE d.t (c INT64 REFERENCES d.u (c))",
            ],
            expected_distinct: 4,
        },
        DistinctTreesTestCase {
            description: "a table with and without DEFAULT COLLATE, TEMP and TEMPORARY",
            texts: &[
                "CREATE TABLE d.t (c STRING) DEFAULT COLLATE 'und:ci'",
                "CREATE TABLE d.t (c STRING)",
                "CREATE TEMP TABLE t (c STRING)",
                "CREATE TEMPORARY TABLE t (c STRING)",
            ],
            expected_distinct: 4,
        },
        DistinctTreesTestCase {
            description: "a row access policy, without ACCESS and without FILTER",
            texts: &[
                "CREATE ROW ACCESS POLICY p ON d.t FILTER USING (TRUE)",
                "CREATE ROW POLICY p ON d.t FILTER USING (TRUE)",
                "CREATE ROW ACCESS POLICY p ON d.t USING (TRUE)",
            ],
            expected_distinct: 3,
        },
        DistinctTreesTestCase {
            description: "an identity's mode written ALWAYS and left to its default",
            texts: &[
                "ALTER TABLE d.t ALTER COLUMN c SET GENERATED ALWAYS AS IDENTITY ()",
                "ALTER TABLE d.t ALTER COLUMN c SET GENERATED AS IDENTITY ()",
            ],
            expected_distinct: 2,
        },
        DistinctTreesTestCase {
            description: "a four-part path with its first parts backquoted and not",
            texts: &["DROP ASSIGNMENT `p`.`us`.r.a", "DROP ASSIGNMENT p.us.r.a"],
            expected_distinct: 2,
        },
        DistinctTreesTestCase {
            description: "a connection path backquoted whole and not quoted",
            texts: &[
                "CREATE MODEL d.m REMOTE WITH CONNECTION `p.us.c` OPTIONS (endpoint = 'e')",
                "CREATE MODEL d.m REMOTE WITH CONNECTION p.us.c OPTIONS (endpoint = 'e')",
            ],
            expected_distinct: 2,
        },
    ];
    for test_case in test_cases {
        let trees: Vec<_> = test_case
            .texts
            .iter()
            .map(|text| parse(text).map(|parsed| parsed.statements))
            .collect();
        assert!(
            trees.iter().all(Result::is_ok),
            "{}: every form parses",
            test_case.description
        );
        let distinct: usize = trees
            .iter()
            .enumerate()
            .filter(|(index, current)| !trees[..*index].contains(current))
            .count();
        assert_eq!(
            distinct, test_case.expected_distinct,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_string_tables_and_reserved_field_names_when_parsing_then_the_verdict_is_googlesql() {
    let test_cases = [
        VerdictTestCase {
            description: "a string literal names a table, which BigQuery refuses only after parsing",
            sql: "SELECT * FROM 'v1' AS x FOR SYSTEM_TIME AS OF CURRENT_TIMESTAMP()",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a string literal names a MERGE source",
            sql: "MERGE d.t USING 'v1' ON TRUE WHEN MATCHED THEN DELETE",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a string literal is no MERGE target",
            sql: "MERGE 'v1' USING d.t ON TRUE WHEN MATCHED THEN DELETE",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a bytes literal names no table",
            sql: "SELECT * FROM b'v1'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a table named by a string takes no arguments",
            sql: "SELECT * FROM 'v1' (1)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a reserved word names a field of a parenthesised or called value",
            sql: "SELECT (1).SELECT, f(1).FROM, STRUCT(1 AS v1).SELECT, [1].SELECT",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a reserved word names a field after a first field of a literal",
            sql: "SELECT ( 1 . v1 . SELECT )",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a reserved word names no field of a number",
            sql: "SELECT ( 1 . SELECT )",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a node label condition is spelled IS or :, never both",
            sql: "GRAPH g MATCH (n IS : t1) RETURN n.c AS a",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "an edge label condition is spelled IS or :, never both",
            sql: "GRAPH g MATCH -[e IS : t1]-> RETURN e.c AS a",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a GRAPH_TABLE label condition is spelled IS or :, never both",
            sql: "SELECT * FROM GRAPH_TABLE ( g MATCH (n IS : t1) COLUMNS (n.c AS a) )",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a reserved word names no field of NULL",
            sql: "SELECT NULL . SELECT",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a reserved word names no field of a typed literal",
            sql: "SELECT JSON '{}' . SELECT",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            verdict(test_case.sql),
            test_case.expected_verdict,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_written_forms_when_parsing_then_the_tree_keeps_what_was_written() {
    let test_cases = [
        OptionalValueTestCase {
            description: "IN UNNEST keeps the array as its UNNEST",
            sql: "SELECT 1 IN UNNEST([1, 2])",
            pointer: "/0/select/expressions/0/in/unnest/function/name",
            expected_json: Some("\"ARRAY\""),
        },
        OptionalValueTestCase {
            description: "IN UNNEST holds no list item",
            sql: "SELECT 1 IN UNNEST([1, 2])",
            pointer: "/0/select/expressions/0/in/expressions/0",
            expected_json: None,
        },
        OptionalValueTestCase {
            description: "DELETE with FROM",
            sql: "DELETE FROM d.t WHERE TRUE",
            pointer: "/0/delete/no_from",
            expected_json: Some("false"),
        },
        OptionalValueTestCase {
            description: "DELETE without FROM marks the missing FROM",
            sql: "DELETE d.t WHERE TRUE",
            pointer: "/0/delete/no_from",
            expected_json: Some("true"),
        },
        OptionalValueTestCase {
            description: "INSERT with INTO",
            sql: "INSERT INTO d.t VALUES (1)",
            pointer: "/0/insert/no_into",
            expected_json: None,
        },
        OptionalValueTestCase {
            description: "INSERT without INTO marks the missing INTO",
            sql: "INSERT d.t VALUES (1)",
            pointer: "/0/insert/no_into",
            expected_json: Some("true"),
        },
        OptionalValueTestCase {
            description: "MERGE with INTO",
            sql: "MERGE INTO d.t USING d.s ON TRUE WHEN MATCHED THEN DELETE",
            pointer: "/0/merge/no_into",
            expected_json: None,
        },
        OptionalValueTestCase {
            description: "MERGE without INTO marks the missing INTO",
            sql: "MERGE d.t USING d.s ON TRUE WHEN MATCHED THEN DELETE",
            pointer: "/0/merge/no_into",
            expected_json: Some("true"),
        },
        OptionalValueTestCase {
            description: "FULL UNION keeps its side",
            sql: "SELECT 1 FULL UNION ALL BY NAME SELECT 1",
            pointer: "/0/union/side",
            expected_json: Some("\"FULL\""),
        },
        OptionalValueTestCase {
            description: "FULL UNION without OUTER",
            sql: "SELECT 1 FULL UNION ALL BY NAME SELECT 1",
            pointer: "/0/union/outer",
            expected_json: None,
        },
        OptionalValueTestCase {
            description: "FULL OUTER UNION keeps OUTER",
            sql: "SELECT 1 FULL OUTER UNION ALL BY NAME SELECT 1",
            pointer: "/0/union/outer",
            expected_json: Some("true"),
        },
        OptionalValueTestCase {
            description: "OUTER UNION with no side",
            sql: "SELECT 1 OUTER UNION ALL BY NAME SELECT 1",
            pointer: "/0/union/side",
            expected_json: None,
        },
        OptionalValueTestCase {
            description: "LEFT OUTER INTERSECT keeps its side",
            sql: "SELECT 1 LEFT OUTER INTERSECT ALL BY NAME SELECT 1",
            pointer: "/0/intersect/side",
            expected_json: Some("\"LEFT\""),
        },
        OptionalValueTestCase {
            description: "LEFT EXCEPT keeps its side",
            sql: "SELECT 1 LEFT EXCEPT DISTINCT BY NAME SELECT 1",
            pointer: "/0/except/side",
            expected_json: Some("\"LEFT\""),
        },
        OptionalValueTestCase {
            description: "LEFT EXCEPT without OUTER",
            sql: "SELECT 1 LEFT EXCEPT DISTINCT BY NAME SELECT 1",
            pointer: "/0/except/outer",
            expected_json: None,
        },
        OptionalValueTestCase {
            description: "a GRANT to a string grantee says STRING",
            sql: "GRANT x ON TABLE d.t TO 'user:a@example.com'",
            pointer: "/0/grant/principals/0/kind",
            expected_json: Some("\"STRING\""),
        },
        OptionalValueTestCase {
            description: "a REVOKE from a raw string grantee says STRING",
            sql: "REVOKE x ON TABLE d.t FROM r'user:a@example.com'",
            pointer: "/0/revoke/principals/0/kind",
            expected_json: Some("\"STRING\""),
        },
        OptionalValueTestCase {
            description: "a struct field written without a name has an empty name",
            sql: "SELECT CAST(NULL AS STRUCT<INT64>)",
            pointer: "/0/select/expressions/0/cast/to/fields/0/name",
            expected_json: Some("\"\""),
        },
        OptionalValueTestCase {
            description: "a TABLE column written without a name has an empty name",
            sql: "CREATE TABLE FUNCTION d.f () RETURNS TABLE<INT64> AS SELECT 1",
            pointer: "/0/create_object/operands/1/tuple/expressions/1/data_type/fields/0/0",
            expected_json: Some("\"\""),
        },
        OptionalValueTestCase {
            description: "BIGNUMERIC keeps its precision and scale as numbers",
            sql: "SELECT CAST(NULL AS BIGNUMERIC(10, 2))",
            pointer: "/0/select/expressions/0/cast/to",
            expected_json: Some(
                r#"{"data_type":"named","name":"BIGNUMERIC","precision":10,"scale":2}"#,
            ),
        },
        OptionalValueTestCase {
            description: "ALL COLUMNS keeps its WITH COLUMN OPTIONS",
            sql: "CREATE SEARCH INDEX i ON d.t (ALL COLUMNS WITH COLUMN OPTIONS (c OPTIONS (index_granularity = 'COLUMN')))",
            pointer: "/0/create_object/operands/1/tuple/expressions/1/tuple/expressions/0/var/this",
            expected_json: Some("\"WITH COLUMN OPTIONS\""),
        },
        OptionalValueTestCase {
            description: "a RANGE type is a range",
            sql: "SELECT RANGE<DATE> '[2020-01-01, 2020-02-01)'",
            pointer: "/0/select/expressions/0/cast/to/data_type",
            expected_json: Some("\"range\""),
        },
        OptionalValueTestCase {
            description: "a RANGE type keeps its element type",
            sql: "SELECT RANGE<DATE> '[2020-01-01, 2020-02-01)'",
            pointer: "/0/select/expressions/0/cast/to/element_type/data_type",
            expected_json: Some("\"date\""),
        },
    ];
    for test_case in test_cases {
        let parsed = parse(test_case.sql).expect(test_case.description);
        let tree: Value = serde_json::to_value(&parsed.statements).expect(test_case.description);
        assert_eq!(
            tree.pointer(test_case.pointer)
                .filter(|value| !value.is_null())
                .map(Value::to_string)
                .as_deref(),
            test_case.expected_json,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_parenthesized_tuple_when_its_items_are_named_then_only_struct_takes_the_names() {
    let test_cases = [
        VerdictTestCase {
            description: "a parenthesized tuple's items take no alias, as BigQuery refuses this ML.TRANSLATE settings argument",
            sql: "SELECT * FROM ML.TRANSLATE(MODEL m, TABLE t, ('TRANSLATE_TEXT' AS translate_mode, 'zh-CN' AS target_language_code))",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a later tuple item takes no alias either",
            sql: "SELECT ('a', 'b' AS y)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "nor a bare alias",
            sql: "SELECT ('a' x, 'b' y)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "STRUCT names its items",
            sql: "SELECT STRUCT('a' AS x, 'b' AS y), (1, 2)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            verdict(test_case.sql),
            test_case.expected_verdict,
            "{}",
            test_case.description
        );
    }
}
