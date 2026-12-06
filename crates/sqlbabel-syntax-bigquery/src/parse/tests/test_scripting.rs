//! Verdicts and trees of BigQuery's scripting, session, load and export statements.

use crate::parse::main::parse::parse;
use crate::parse::tests::helpers::verdict;
use crate::parse::tests::test_types::{DistinctTreesTestCase, ExpectedVerdict, VerdictTestCase};

#[test]
fn given_a_script_statement_when_parsing_then_the_verdict_is_googlesql() {
    let test_cases = [
        VerdictTestCase {
            description: "a block with an exception handler and empty bodies",
            sql: "BEGIN EXCEPTION WHEN ERROR THEN END",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "an exception handler needs WHEN ERROR",
            sql: "BEGIN SELECT 1; EXCEPTION ERROR THEN SELECT 1; END",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a labelled loop repeats its label after END LOOP",
            sql: "l1: LOOP LEAVE l1; END LOOP l1",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a backquoted label",
            sql: "`l1 Q`: WHILE TRUE DO BREAK; END WHILE",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "an end label must repeat the begin label",
            sql: "l1: BEGIN SELECT 1; END l2",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a label stands only before a block or a loop",
            sql: "l1: SELECT 1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a body member ends with a semicolon",
            sql: "IF TRUE THEN SELECT 1 END IF",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "FOR iterates a parenthesised query",
            sql: "FOR v1 IN (SELECT 1) DO RETURN; END FOR",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "FOR takes no value list",
            sql: "FOR v1 IN (1) DO SELECT 1; END FOR",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "RAISE with its message",
            sql: "RAISE USING MESSAGE = 'm'",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "nested blocks split only at their own semicolons",
            sql: "BEGIN BEGIN SELECT 1; END; END; SELECT 1",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "SET of a list of variables",
            sql: "SET (v1, v2) = (1, 2)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "SET of a system variable",
            sql: "SET @@time_zone = 'UTC'",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "DECLARE needs a type or a default",
            sql: "DECLARE v1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "EXECUTE IMMEDIATE with INTO and USING",
            sql: "EXECUTE IMMEDIATE 'SELECT ?' INTO v1 USING 1 AS x",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "EXECUTE takes IMMEDIATE",
            sql: "EXECUTE 1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ASSERT with its description",
            sql: "ASSERT TRUE AS 'a'",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "EXPORT DATA with a connection",
            sql: "EXPORT DATA WITH CONNECTION p.us.c1 OPTIONS (uri = 'gs://b/*') AS SELECT 1",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "EXPORT names DATA or MODEL",
            sql: "EXPORT OPTIONS (uri = 'gs://b/*') AS SELECT 1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "LOAD DATA with every clause",
            sql: "LOAD DATA OVERWRITE TEMP TABLE d.t1 (c1 INT64) OVERWRITE PARTITIONS (c1 = 1) \
                  PARTITION BY c1 CLUSTER BY c1 OPTIONS () FROM FILES () \
                  WITH PARTITION COLUMNS (c2 INT64) WITH CONNECTION p.us.c1",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "LOAD DATA's partition columns are not an empty list",
            sql: "LOAD DATA INTO d.t1 FROM FILES () WITH PARTITION COLUMNS ()",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "LOAD DATA's column list is not empty",
            sql: "LOAD DATA INTO d.t1 () FROM FILES ()",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "UNDROP SCHEMA with IF NOT EXISTS and OPTIONS",
            sql: "UNDROP SCHEMA IF NOT EXISTS d OPTIONS (location = 'us')",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "DROP ALL ROW POLICIES without ACCESS",
            sql: "DROP ALL ROW POLICIES ON d.t1",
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

#[test]
fn given_statements_written_differently_when_parsing_then_each_tree_keeps_what_was_written() {
    let test_cases = [
        DistinctTreesTestCase {
            description: "a top-level IF is not an IF inside a block",
            texts: &["IF TRUE THEN END IF", "BEGIN IF TRUE THEN END IF; END"],
            expected_distinct: 2,
        },
        DistinctTreesTestCase {
            description: "an ELSE with an empty body is kept apart from no ELSE",
            texts: &["IF TRUE THEN END IF", "IF TRUE THEN ELSE END IF"],
            expected_distinct: 2,
        },
        DistinctTreesTestCase {
            description: "the jump keywords keep their spelling",
            texts: &["BREAK", "LEAVE", "CONTINUE", "ITERATE"],
            expected_distinct: 4,
        },
        DistinctTreesTestCase {
            description: "a written end label is kept",
            texts: &["l1: LOOP END LOOP", "l1: LOOP END LOOP l1"],
            expected_distinct: 2,
        },
        DistinctTreesTestCase {
            description: "RAISE keeps its message",
            texts: &["RAISE", "RAISE USING MESSAGE = 'm'"],
            expected_distinct: 2,
        },
        DistinctTreesTestCase {
            description: "SET of one variable is not SET of a parenthesised list",
            texts: &["SET v1 = 1", "SET (v1) = (1)", "SET @@v1 = 1"],
            expected_distinct: 3,
        },
        DistinctTreesTestCase {
            description: "TRANSACTION is kept when written",
            texts: &[
                "BEGIN",
                "BEGIN TRANSACTION",
                "COMMIT",
                "COMMIT TRANSACTION",
                "ROLLBACK",
                "ROLLBACK TRANSACTION",
            ],
            expected_distinct: 6,
        },
        DistinctTreesTestCase {
            description: "LOAD DATA keeps OVERWRITE or INTO and TEMP or TEMPORARY",
            texts: &[
                "LOAD DATA OVERWRITE d.t1 FROM FILES ()",
                "LOAD DATA INTO d.t1 FROM FILES ()",
                "LOAD DATA INTO TEMP TABLE d.t1 FROM FILES ()",
                "LOAD DATA INTO TEMPORARY TABLE d.t1 FROM FILES ()",
            ],
            expected_distinct: 4,
        },
        DistinctTreesTestCase {
            description: "EXECUTE IMMEDIATE keeps INTO apart from USING",
            texts: &[
                "EXECUTE IMMEDIATE 1 INTO v1",
                "EXECUTE IMMEDIATE 1 USING v1",
            ],
            expected_distinct: 2,
        },
        DistinctTreesTestCase {
            description: "UNDROP keeps IF NOT EXISTS and OPTIONS",
            texts: &[
                "UNDROP SCHEMA d",
                "UNDROP SCHEMA IF NOT EXISTS d",
                "UNDROP SCHEMA d OPTIONS (location = 'us')",
            ],
            expected_distinct: 3,
        },
        DistinctTreesTestCase {
            description: "a dropped row policy keeps ACCESS and its table",
            texts: &[
                "DROP ALL ROW ACCESS POLICIES ON d.t1",
                "DROP ALL ROW POLICIES ON d.t1",
                "DROP ROW ACCESS POLICY p ON d.t1",
                "DROP ROW ACCESS POLICY p ON d.t2",
            ],
            expected_distinct: 4,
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
