//! BigQuery literals written raw, as adjacent pieces or plain: each form keeps its own tree.

use crate::parse::main::parse::parse;
use crate::parse::tests::test_types::DistinctTreesTestCase;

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
fn given_in_unnest_when_parsing_then_the_array_is_the_in_nodes_unnest_and_not_a_list_item() {
    let parsed = parse("SELECT 1 IN UNNEST([1, 2])").expect("IN UNNEST parses");
    let tree: serde_json::Value = serde_json::to_value(&parsed.statements).expect("serialises");
    let node: &serde_json::Value = &tree[0]["select"]["expressions"][0]["in"];
    assert!(
        node["expressions"].as_array().is_none_or(Vec::is_empty),
        "{node}"
    );
    assert_eq!(node["unnest"]["function"]["name"], "ARRAY", "{node}");
}

#[test]
fn given_delete_without_from_when_parsing_then_the_tree_marks_the_missing_from() {
    for (sql, expected_no_from) in [
        ("DELETE FROM d.t WHERE TRUE", false),
        ("DELETE d.t WHERE TRUE", true),
    ] {
        let parsed = parse(sql).expect("DELETE parses");
        let tree: serde_json::Value = serde_json::to_value(&parsed.statements).expect("serialises");
        assert_eq!(tree[0]["delete"]["no_from"], expected_no_from, "{sql}");
    }
}

#[test]
fn given_insert_or_merge_without_into_when_parsing_then_the_tree_marks_the_missing_into() {
    let test_cases = [
        ("INSERT INTO d.t VALUES (1)", "insert", false),
        ("INSERT d.t VALUES (1)", "insert", true),
        (
            "MERGE INTO d.t USING d.s ON TRUE WHEN MATCHED THEN DELETE",
            "merge",
            false,
        ),
        (
            "MERGE d.t USING d.s ON TRUE WHEN MATCHED THEN DELETE",
            "merge",
            true,
        ),
    ];
    for (sql, node, expected_no_into) in test_cases {
        let parsed = parse(sql).expect("the statement parses");
        let tree: serde_json::Value = serde_json::to_value(&parsed.statements).expect("serialises");
        assert_eq!(
            tree[0][node]["no_into"].as_bool().unwrap_or(false),
            expected_no_into,
            "{sql}"
        );
    }
}

#[test]
fn given_a_set_operation_side_when_parsing_then_the_written_side_and_outer_are_kept() {
    let test_cases = [
        (
            "SELECT 1 FULL UNION ALL BY NAME SELECT 1",
            Some("FULL"),
            false,
        ),
        (
            "SELECT 1 FULL OUTER UNION ALL BY NAME SELECT 1",
            Some("FULL"),
            true,
        ),
        ("SELECT 1 OUTER UNION ALL BY NAME SELECT 1", None, true),
        (
            "SELECT 1 LEFT OUTER INTERSECT ALL BY NAME SELECT 1",
            Some("LEFT"),
            true,
        ),
        (
            "SELECT 1 LEFT EXCEPT DISTINCT BY NAME SELECT 1",
            Some("LEFT"),
            false,
        ),
    ];
    for (sql, expected_side, expected_outer) in test_cases {
        let parsed = parse(sql).expect("the set operation parses");
        let tree: serde_json::Value = serde_json::to_value(&parsed.statements).expect("serialises");
        let node: &serde_json::Value = tree[0]
            .as_object()
            .and_then(|object| object.values().next())
            .expect("one set operation node");
        assert_eq!(node["side"].as_str(), expected_side, "{sql}");
        assert_eq!(
            node["outer"].as_bool().unwrap_or(false),
            expected_outer,
            "{sql}"
        );
    }
}

#[test]
fn given_a_string_grantee_when_parsing_then_its_kind_says_string() {
    for sql in [
        "GRANT x ON TABLE d.t TO 'user:a@example.com'",
        "REVOKE x ON TABLE d.t FROM r'user:a@example.com'",
    ] {
        let parsed = parse(sql).expect("the grant parses");
        let tree: serde_json::Value = serde_json::to_value(&parsed.statements).expect("serialises");
        let node: &serde_json::Value = tree[0]
            .as_object()
            .and_then(|object| object.values().next())
            .expect("one grant node");
        assert_eq!(node["principals"][0]["kind"], "STRING", "{sql}");
    }
}

#[test]
fn given_a_range_type_when_parsing_then_its_element_type_is_structured() {
    let parsed = parse("SELECT RANGE<DATE> '[2020-01-01, 2020-02-01)'").expect("parses");
    let tree: serde_json::Value = serde_json::to_value(&parsed.statements).expect("serialises");
    let to: &serde_json::Value = &tree[0]["select"]["expressions"][0]["cast"]["to"];
    assert_eq!(to["data_type"], "range", "{to}");
    assert_eq!(to["element_type"]["data_type"], "date", "{to}");
}
