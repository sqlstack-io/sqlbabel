use crate::helpers::{convert_outcome, databricks_column, run_convert};
use crate::test_types::{ChainValueTestCase, ConvertTestCase, RunErrorTestCase};

#[test]
fn given_databricks_subscripts_map_dots_collected_sets_and_collection_json_when_running_then_duckdb_returns_what_databricks_returns()
 {
    let test_cases = [
        ChainValueTestCase {
            description: "an array subscript by a BIGINT counts from 0, as by an INT",
            sql: "SELECT x1[x2] AS r FROM VALUES (array(3, 1, 2), CAST(2 AS BIGINT)) AS input(x1, x2)",
            expected_value: "Int(2)",
        },
        ChainValueTestCase {
            description: "a STRING-keyed map subscript by an INT reads the key the INT's text spells, NULL for a key the map lacks",
            sql: "SELECT m[x] AS r FROM VALUES (1, map('1', 10, 'b', 2), 1), (2, map('a', 1), 0) AS input(ordinal, m, x) ORDER BY ordinal",
            expected_value: "Int(10), Null",
        },
        ChainValueTestCase {
            description: "a dot on a STRING-keyed map reads the key the identifier spells, NULL for a key the map lacks",
            sql: "SELECT map('three', x1).three AS a, map('three', x1).four AS b FROM VALUES (3) AS input(x1)",
            expected_value: "Int(3)",
        },
        ChainValueTestCase {
            description: "COLLECT_SET of one distinct value besides NULLs returns it once",
            sql: "SELECT collect_set(x1) AS r FROM VALUES ('x'), ('x'), (NULL) AS input(x1)",
            expected_value: r#"Text("[\"x\"]")"#,
        },
        ChainValueTestCase {
            description: "FLATTEN joins an array of arrays in order, keeping NULL elements, and is NULL where any array in it is NULL",
            sql: "SELECT FLATTEN(x1) AS r FROM VALUES (1, array(array(1, 2), array(), array(3, NULL))), (2, array(array(4), CAST(NULL AS ARRAY<INT>))), (3, CAST(array() AS ARRAY<ARRAY<INT>>)) AS input(ordinal, x1) ORDER BY ordinal",
            expected_value: r#"Text("[\"1\",\"2\",\"3\",null]"), Null, Text("[]")"#,
        },
        ChainValueTestCase {
            description: "SENTENCES splits text of one sentence into its words at spaces, commas between letters, hyphens between digits and pictographs, and gives no sentence for empty text",
            sql: "SELECT SENTENCES(x1) AS r FROM VALUES (1, 'Spark SQL'), (2, 'a,b,c'), (3, '2016-07-30'), (4, 'é😀 ü'), (5, '') AS input(ordinal, x1) ORDER BY ordinal",
            expected_value: r#"Text("[[\"Spark\",\"SQL\"]]"), Text("[[\"a\",\"b\",\"c\"]]"), Text("[[\"2016\",\"07\",\"30\"]]"), Text("[[\"é\",\"ü\"]]"), Text("[]")"#,
        },
        ChainValueTestCase {
            description: "COLLECT_SET over no rows is the empty array",
            sql: "SELECT collect_set(x1) AS r FROM VALUES (1) AS input(x1) WHERE x1 > 5",
            expected_value: r#"Text("[]")"#,
        },
        ChainValueTestCase {
            description: "SIZE of COLLECT_SET counts the distinct values whatever their order",
            sql: "SELECT size(collect_set(x1)) AS r FROM VALUES (1), (2), (2), (NULL) AS input(x1)",
            expected_value: "Int(2)",
        },
        ChainValueTestCase {
            description: "TO_JSON of an array of structs writes each struct's JSON without its NULL fields",
            sql: "SELECT to_json(array(named_struct('p', x1, 'q', NULL), named_struct('p', CAST(NULL AS INT), 'q', NULL))) AS r \
                  FROM VALUES (4) AS input(x1)",
            expected_value: r#"Text("[{\"p\":4},{}]")"#,
        },
        ChainValueTestCase {
            description: "TO_JSON of a map with integer keys writes each key as a JSON string, as Databricks writes map(1, 'x')",
            sql: "SELECT to_json(map(x1, 'x', 20, NULL)) AS r FROM VALUES (1) AS input(x1)",
            expected_value: r#"Text("{\"1\":\"x\",\"20\":null}")"#,
        },
        ChainValueTestCase {
            description: "an ARRAY of structs holding an ARRAY is returned as Databricks returns it, each integer element quoted, NULL and empty arrays kept",
            sql: "SELECT array(named_struct('p', x1, 'q', x2)) AS r FROM VALUES (array(1, NULL, 3), 'a'), (CAST(array() AS ARRAY<INT>), CAST(NULL AS STRING)), (CAST(NULL AS ARRAY<INT>), 'b') AS input(x1, x2)",
            expected_value: r#"Text("[{\"p\":[\"1\",null,\"3\"],\"q\":\"a\"}]"), Text("[{\"p\":[],\"q\":null}]"), Text("[{\"p\":null,\"q\":\"b\"}]")"#,
        },
        ChainValueTestCase {
            description: "TO_JSON of an ARRAY of structs holding an ARRAY writes each array as JSON, without the struct's NULL fields",
            sql: "SELECT to_json(array(named_struct('p', x1, 'q', x2))) AS r FROM VALUES (array(1, NULL, 3), 'a'), (CAST(array() AS ARRAY<INT>), CAST(NULL AS STRING)), (CAST(NULL AS ARRAY<INT>), 'b') AS input(x1, x2)",
            expected_value: r#"Text("[{\"p\":[1,null,3],\"q\":\"a\"}]"), Text("[{\"p\":[]}]"), Text("[{\"q\":\"b\"}]")"#,
        },
        ChainValueTestCase {
            description: "the elements of an ARRAY of structs holding an ARRAY read back as that ARRAY",
            sql: "SELECT size(array(named_struct('p', x1))[0].p) AS r FROM VALUES (array(1, 2)), (CAST(array() AS ARRAY<INT>)) AS input(x1)",
            expected_value: "Int(2), Int(0)",
        },
        ChainValueTestCase {
            description: "SIZE of an ARRAY of structs counts its structs, an empty array inside one included",
            sql: "SELECT size(array(named_struct('p', x1), named_struct('p', x1))) AS r FROM VALUES (array(1, 2)), (CAST(array() AS ARRAY<INT>)) AS input(x1)",
            expected_value: "Int(2), Int(2)",
        },
        ChainValueTestCase {
            description: "TO_JSON of a MAP of arrays writes each key's array in insertion order, an integer key as a JSON string",
            sql: "SELECT to_json(map(CAST(x1 % 100 AS TINYINT), array(x1), CAST(-1 AS TINYINT), CAST(NULL AS ARRAY<INT>))) AS r FROM VALUES (2147483646), (-5) AS input(x1)",
            expected_value: r#"Text("{\"46\":[2147483646],\"-1\":null}"), Text("{\"-5\":[-5],\"-1\":null}")"#,
        },
        ChainValueTestCase {
            description: "MAP keeps a NULL value beside a key that can raise, as Databricks evaluates both",
            sql: "SELECT to_json(map(x1, 'x', x1 + 1, NULL)) AS r FROM VALUES (-5), (2147483646) AS input(x1)",
            expected_value: r#"Text("{\"-5\":\"x\",\"-4\":null}"), Text("{\"2147483646\":\"x\",\"2147483647\":null}")"#,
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
fn given_databricks_subscripts_and_collected_sets_whose_result_no_rule_reproduces_when_running_then_duckdb_raises()
 {
    let test_cases = [
        RunErrorTestCase {
            description: "SENTENCES raises for text ending a sentence, whose breaks no recording shows",
            sql: "SELECT SENTENCES(x1) AS r FROM VALUES ('Hi there. Bye') AS input(x1)",
            expected_mention: "SENTENCES of text no recording shows",
        },
        RunErrorTestCase {
            description: "an array subscript by a BIGINT past the array's end raises as by an INT",
            sql: "SELECT x1[x2] AS r FROM VALUES (array(3, 1, 2), CAST(3 AS BIGINT)) AS input(x1, x2)",
            expected_mention: "the index is outside the array",
        },
        RunErrorTestCase {
            description: "an array subscript by a BIGINT outside INT, which Databricks narrows to INT, raises",
            sql: "SELECT x1[x2] AS r FROM VALUES (array(3, 1, 2), CAST(4294967296 AS BIGINT)) AS input(x1, x2)",
            expected_mention: "no rule reads an array index outside INT",
        },
        RunErrorTestCase {
            description: "COLLECT_SET of several distinct values, whose order Databricks does not define, raises",
            sql: "SELECT collect_set(x1) AS r FROM VALUES ('a'), ('b') AS input(x1)",
            expected_mention: "collect_list_order",
        },
    ];
    for test_case in test_cases {
        let error = databricks_column(test_case.sql).err();

        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_databricks_subscript_of_a_scalar_when_converting_then_convert_refuses_it_as_databricks_rejects_it()
 {
    let test_cases = [ConvertTestCase {
        description: "a subscript of a STRING, which Databricks rejects",
        sql: "SELECT x1[0] AS r FROM VALUES ('x') AS input(x1)",
        flags: &["--dialect", "databricks"],
        mention: "error[SBL0003]",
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
