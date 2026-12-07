//! Differential privacy, aggregation thresholds, WITH expressions and pipe set operators keep their trees.

use crate::parse::main::parse_strict::parse_strict;
use crate::parse::tests::test_types::{NullNodeTestCase, TreePairTestCase};

#[test]
fn given_privacy_clauses_and_pipe_set_operators_when_parsing_then_the_tree_keeps_each_part() {
    let tree = |sql: &str| {
        let parsed = parse_strict(sql).unwrap_or_else(|_| panic!("{sql} parses"));
        assert!(parsed.gaps.is_empty(), "{sql} keeps no gap");
        parsed.statements
    };
    let test_cases = [
        TreePairTestCase {
            description: "a differential privacy query is not the plain aggregate",
            sql: "SELECT WITH DIFFERENTIAL_PRIVACY OPTIONS (epsilon = 1) COUNT(*) FROM t",
            other_sql: "SELECT COUNT(*) FROM t",
            expected_same: false,
        },
        TreePairTestCase {
            description: "an aggregation threshold is not differential privacy",
            sql: "SELECT WITH AGGREGATION_THRESHOLD OPTIONS (threshold = 3) COUNT(*) FROM t",
            other_sql: "SELECT WITH DIFFERENTIAL_PRIVACY OPTIONS (threshold = 3) COUNT(*) FROM t",
            expected_same: false,
        },
        TreePairTestCase {
            description: "an aggregation threshold keeps an empty OPTIONS it writes",
            sql: "SELECT WITH AGGREGATION_THRESHOLD OPTIONS () COUNT(*) FROM t",
            other_sql: "SELECT WITH AGGREGATION_THRESHOLD COUNT(*) FROM t",
            expected_same: false,
        },
        TreePairTestCase {
            description: "a privacy option's value is kept",
            sql: "SELECT WITH DIFFERENTIAL_PRIVACY OPTIONS (epsilon = 1) COUNT(*) FROM t",
            other_sql: "SELECT WITH DIFFERENTIAL_PRIVACY OPTIONS (epsilon = 2) COUNT(*) FROM t",
            expected_same: false,
        },
        TreePairTestCase {
            description: "an aggregate's GROUP BY keys are kept",
            sql: "SELECT SUM(x GROUP BY y) FROM t",
            other_sql: "SELECT SUM(x GROUP BY z) FROM t",
            expected_same: false,
        },
        TreePairTestCase {
            description: "an aggregate's HAVING after its GROUP BY is kept",
            sql: "SELECT SUM(x GROUP BY y HAVING TRUE) FROM t",
            other_sql: "SELECT SUM(x GROUP BY y) FROM t",
            expected_same: false,
        },
        TreePairTestCase {
            description: "a WITH expression keeps which name each binding gives",
            sql: "SELECT WITH(a AS 1, b AS 2, a - b)",
            other_sql: "SELECT WITH(a AS 2, b AS 1, a - b)",
            expected_same: false,
        },
        TreePairTestCase {
            description: "a WITH expression's variable list is not a nested WITH expression",
            sql: "SELECT WITH(a AS 1, b AS 2, b)",
            other_sql: "SELECT WITH(a AS 1, WITH(b AS 2, b))",
            expected_same: false,
        },
        TreePairTestCase {
            description: "a pipe set operation over two queries chains them left to right",
            sql: "FROM t |> UNION ALL (SELECT 1), (SELECT 2)",
            other_sql: "FROM t |> UNION ALL (SELECT 1) |> UNION ALL (SELECT 2)",
            expected_same: true,
        },
        TreePairTestCase {
            description: "a pipe set operation keeps BY NAME",
            sql: "FROM t |> UNION ALL BY NAME (SELECT 1 AS a)",
            other_sql: "FROM t |> UNION ALL (SELECT 1 AS a)",
            expected_same: false,
        },
        TreePairTestCase {
            description: "a pipe set operation keeps its outer mode",
            sql: "FROM t |> LEFT EXCEPT DISTINCT BY NAME (SELECT 1 AS a)",
            other_sql: "FROM t |> FULL EXCEPT DISTINCT BY NAME (SELECT 1 AS a)",
            expected_same: false,
        },
        TreePairTestCase {
            description: "INNER is a pipe set operation's mode",
            sql: "FROM t |> INNER UNION ALL (SELECT 1)",
            other_sql: "FROM t |> UNION ALL (SELECT 1)",
            expected_same: false,
        },
        TreePairTestCase {
            description: "a bare OUTER is not a FULL OUTER pipe set operation",
            sql: "FROM t |> OUTER UNION ALL (SELECT 1)",
            other_sql: "FROM t |> FULL OUTER UNION ALL (SELECT 1)",
            expected_same: false,
        },
        TreePairTestCase {
            description: "a bare OUTER is a pipe set operation's mode",
            sql: "FROM t |> OUTER UNION ALL (SELECT 1)",
            other_sql: "FROM t |> UNION ALL (SELECT 1)",
            expected_same: false,
        },
        TreePairTestCase {
            description: "a pipe WITH's trailing comma leaves its items as written",
            sql: "FROM t |> WITH a AS (SELECT 1), b AS (SELECT 2), |> SELECT 1",
            other_sql: "FROM t |> WITH a AS (SELECT 1), b AS (SELECT 2) |> SELECT 1",
            expected_same: true,
        },
        TreePairTestCase {
            description: "a leading pipe set operation keeps its outer mode",
            sql: "|> LEFT UNION ALL BY NAME (SELECT 1 AS c1)",
            other_sql: "|> FULL UNION ALL BY NAME (SELECT 1 AS c1)",
            expected_same: false,
        },
        TreePairTestCase {
            description: "a leading pipe set operation keeps its BY NAME column list",
            sql: "|> OUTER UNION ALL BY NAME ON (c1) (SELECT 1 AS c1)",
            other_sql: "|> OUTER UNION ALL BY NAME (SELECT 1 AS c1)",
            expected_same: false,
        },
        TreePairTestCase {
            description: "a statement that starts with a pipe operator keeps the operators it chains",
            sql: "|> UNION ALL (SELECT 1) |> WHERE TRUE",
            other_sql: "|> UNION ALL (SELECT 1)",
            expected_same: false,
        },
        TreePairTestCase {
            description: "a pipe WITH keeps its query",
            sql: "FROM t |> WITH a AS (SELECT 1) |> SELECT 1",
            other_sql: "FROM t |> WITH a AS (SELECT 2) |> SELECT 1",
            expected_same: false,
        },
        TreePairTestCase {
            description: "a parenthesised extension field keeps its path",
            sql: "SELECT x.(a.b) FROM t",
            other_sql: "SELECT x.(a.c) FROM t",
            expected_same: false,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            tree(test_case.sql) == tree(test_case.other_sql),
            test_case.expected_same,
            "{}",
            test_case.description
        );
    }
    assert!(
        parse_strict("WITH a AS (SELECT 1), SELECT 1").is_err(),
        "only a pipe WITH takes a trailing comma"
    );
}

#[test]
fn given_a_statement_of_pipe_operators_alone_when_parsing_then_no_input_is_invented() {
    let test_cases = [
        NullNodeTestCase {
            description: "a leading pipe set operation has no left input",
            sql: "|> UNION ALL (SELECT 1)",
            expected_null_nodes: 0,
        },
        NullNodeTestCase {
            description: "a leading pipe set operation with a mode and two inputs has no left input",
            sql: "|> FULL OUTER UNION ALL BY NAME ON (c1) (SELECT 1 AS c1), (SELECT 2 AS c1)",
            expected_null_nodes: 0,
        },
        NullNodeTestCase {
            description: "leading pipe operators list without an input",
            sql: "|> WHERE TRUE |> SELECT 1",
            expected_null_nodes: 0,
        },
    ];
    for test_case in test_cases {
        let parsed = parse_strict(test_case.sql)
            .unwrap_or_else(|_| panic!("{}: parses", test_case.description));
        let tree: String = serde_json::to_string(&parsed.statements).expect("the tree serializes");
        assert_eq!(
            tree.matches("\"null\"").count(),
            test_case.expected_null_nodes,
            "{}: {tree}",
            test_case.description
        );
    }
}
