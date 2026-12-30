use sqlbabel_convert::snowflake::conversion::main::collect_refusals::collect_refusals;
use sqlbabel_convert::snowflake::conversion::main::convert_statement::convert_statement;
use sqlbabel_convert::snowflake::conversion::models::ConversionOptions;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::types::Schema;
use sqlbabel_syntax::tokens::models::SourceLines;

use crate::analysis::tests::helpers::{collected_summary, converted_sql};
use crate::analysis::tests::test_types::{
    CollectedRefusalsTestCase, CollectedSummary, CollectionIsolationTestCase, ParseOnlyTestCase,
};

#[test]
fn given_parse_only_clauses_when_converting_trees_then_both_entry_points_refuse() {
    let test_cases = [
        ParseOnlyTestCase {
            description: "UNION result clause belongs to the whole statement",
            sql: "SELECT a FROM t UNION SELECT a FROM u FOR XML PATH",
            expected_reason: "no conversion rule for UNION result clause",
        },
        ParseOnlyTestCase {
            description: "EXCEPT result clause belongs to the whole statement",
            sql: "SELECT a FROM t EXCEPT SELECT a FROM u FOR JSON PATH",
            expected_reason: "no conversion rule for EXCEPT result clause",
        },
        ParseOnlyTestCase {
            description: "INTERSECT result clause belongs to the whole statement",
            sql: "SELECT a FROM t INTERSECT SELECT a FROM u FOR JSON AUTO",
            expected_reason: "no conversion rule for INTERSECT result clause",
        },
        ParseOnlyTestCase {
            description: "INSERT TOP belongs to the whole statement",
            sql: "INSERT TOP (2) INTO items(id,v) SELECT id,v FROM parts",
            expected_reason: "no conversion rule for INSERT TOP",
        },
        ParseOnlyTestCase {
            description: "UPDATE TOP belongs to the whole statement",
            sql: "UPDATE TOP (2) PERCENT items SET v=0",
            expected_reason: "no conversion rule for UPDATE TOP",
        },
        ParseOnlyTestCase {
            description: "DELETE TOP belongs to the whole statement",
            sql: "DELETE TOP (2) FROM items WHERE v=0",
            expected_reason: "no conversion rule for DELETE TOP",
        },
        ParseOnlyTestCase {
            description: "a qualified modifier nested inside another call",
            sql: "SELECT ABS(dbo.f(DISTINCT 1))",
            expected_reason: "no conversion rule for qualified call argument modifier",
        },
    ];
    for test_case in test_cases {
        let parsed =
            sqlbabel_parse::sqlserver::parse_strict(test_case.sql).expect(test_case.description);
        assert!(parsed.gaps.is_empty(), "{}", test_case.description);
        let statement = &parsed.statements[0];
        let inputs = (
            &Schema::default(),
            &ConversionOptions::default(),
            &SourceLines::new(test_case.sql),
        );
        let refusal = convert_statement(statement, inputs, ProvenanceLog::default())
            .expect_err(test_case.description);
        assert_eq!(
            refusal.reason, test_case.expected_reason,
            "{}",
            test_case.description
        );
        assert_eq!(
            collect_refusals(statement, inputs).refusals,
            vec![refusal],
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_independent_blockers_when_collecting_refusals_then_every_one_is_listed() {
    let test_cases = [
        CollectedRefusalsTestCase {
            description: "two refused functions in different select items",
            sql: "SELECT COLLATION(note) AS label, COMPRESS(note, 'GZIP') AS score \
                  FROM customers",
            expected_summary: CollectedSummary {
                constructs: vec!["fn:COLLATION".to_owned(), "fn:COMPRESS".to_owned()],
                possibly_incomplete: false,
            },
        },
        CollectedRefusalsTestCase {
            description: "an object star excluding a quoted name, as conversion refuses it",
            sql: "SELECT OBJECT_CONSTRUCT(c.* EXCLUDE (\"note\")) AS v FROM customers AS c",
            expected_summary: CollectedSummary {
                constructs: vec!["node:star".to_owned()],
                possibly_incomplete: false,
            },
        },
        CollectedRefusalsTestCase {
            description: "a refused function in the select list and another in WHERE",
            sql: "SELECT COLLATION(note) AS label FROM customers \
                  WHERE COMPRESS(note, 'GZIP') IS NOT NULL",
            expected_summary: CollectedSummary {
                constructs: vec!["fn:COLLATION".to_owned(), "fn:COMPRESS".to_owned()],
                possibly_incomplete: false,
            },
        },
        CollectedRefusalsTestCase {
            description: "a refused function inside a typed parent: the cast keeps its target type",
            sql: "SELECT CAST(COLLATION(note) AS VARCHAR) || 'x' AS label, \
                  COMPRESS(note, 'GZIP') AS score FROM customers",
            expected_summary: CollectedSummary {
                constructs: vec!["fn:COLLATION".to_owned(), "fn:COMPRESS".to_owned()],
                possibly_incomplete: false,
            },
        },
        CollectedRefusalsTestCase {
            description: "an unknown relation, and a refused function over its columns",
            sql: "SELECT COLLATION(r.reason) AS reason, c.note FROM customers AS c \
                  JOIN returns AS r ON r.customer_id = c.customer_id",
            expected_summary: CollectedSummary {
                constructs: vec!["fn:COLLATION".to_owned(), "statement".to_owned()],
                possibly_incomplete: false,
            },
        },
        CollectedRefusalsTestCase {
            description: "a parent refused over an untyped placeholder may be a knock-on",
            sql: "SELECT MAX(r.amount) AS most FROM returns AS r",
            expected_summary: CollectedSummary {
                constructs: vec!["statement".to_owned()],
                possibly_incomplete: true,
            },
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            collected_summary(test_case.sql),
            test_case.expected_summary,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_converting_statements_when_collecting_refusals_elsewhere_then_their_sql_is_unchanged() {
    let test_cases = [CollectionIsolationTestCase {
        description: "collecting a refused statement leaves later conversions byte-identical",
        converting: &[
            "SELECT customer_id, UPPER(note) AS note FROM customers WHERE customer_id > 10",
            "SELECT o.customer_id, SUM(o.amount) AS total FROM orders AS o \
             JOIN customers AS c ON c.customer_id = o.customer_id GROUP BY o.customer_id",
            "SELECT customer_id, CASE WHEN amount > 10 THEN 'big' ELSE 'small' END AS size \
             FROM orders ORDER BY customer_id",
        ],
        refused: "SELECT COLLATION(note) AS label, COMPRESS(note, 'GZIP') AS score \
                  FROM customers",
        expected_outcome: (3, 2, true),
    }];
    for test_case in test_cases {
        let before = converted_sql(test_case.converting);
        let collected = collected_summary(test_case.refused);
        let after = converted_sql(test_case.converting);
        assert_eq!(
            (
                before.iter().flatten().count(),
                collected.constructs.len(),
                before == after
            ),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}
