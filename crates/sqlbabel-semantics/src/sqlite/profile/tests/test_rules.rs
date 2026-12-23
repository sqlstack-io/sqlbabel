use sqlbabel_syntax::Dialect;

use crate::dialects::constants::SQLITE;
use crate::lineage::tests::helpers::{
    found_findings, owned_findings, shadowing_readings, typed_duckdb_shop_schema,
};
use crate::lineage::tests::test_types::{
    QueryFindingsTestCase, ShadowingReadings, ShadowingTestCase,
};
use crate::sqlite::profile::tests::helpers::sqlite_findings;

const LIKELIHOOD_MESSAGE: &str =
    "LIKELIHOOD's second argument must be a floating-point literal from 0.0 to 1.0";

#[test]
fn given_a_statement_sqlite_3_54_1_refuses_without_a_schema_when_checking_then_its_rule_is_found() {
    let test_cases = [
        QueryFindingsTestCase {
            description: "a scalar built-in with no argument, written f(*) (receipt: wrong number of arguments)",
            sql: "SELECT ( ABS ( * ) )",
            expected_findings: &[(
                "E240",
                "Invalid arity for function 'ABS': got 0, expected 1",
                9,
            )],
        },
        QueryFindingsTestCase {
            description: "an aggregate with no argument, written f(*)",
            sql: "SELECT ( SUM ( * ) )",
            expected_findings: &[(
                "E240",
                "Invalid arity for function 'SUM': got 0, expected 1",
                9,
            )],
        },
        QueryFindingsTestCase {
            description: "COUNT with two arguments",
            sql: "SELECT COUNT ( DISTINCT 1 , 1 ORDER BY 1 , 1 ) FROM t1",
            expected_findings: &[(
                "E240",
                "Invalid arity for function 'COUNT': got 2, expected 0, 1",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "* with no FROM (receipt: no tables specified)",
            sql: "SELECT * WINDOW w1 AS ( )",
            expected_findings: &[("E241", "SELECT * reads no table without a FROM clause", 0)],
        },
        QueryFindingsTestCase {
            description: "a column list filled by DEFAULT VALUES (receipt: 0 values for 1 columns)",
            sql: "REPLACE INTO t1 ( c1 ) DEFAULT VALUES",
            expected_findings: &[("E242", "0 values for 1 columns", 13)],
        },
        QueryFindingsTestCase {
            description: "a column list of two filled by a SELECT of one column",
            sql: "WITH RECURSIVE w1 AS ( SELECT 1 ) , w2 AS ( SELECT 1 ) INSERT OR ABORT INTO main . t1 \
                  AS a1 ( c1 , c2 ) SELECT 1 ON CONFLICT DO NOTHING RETURNING *",
            expected_findings: &[("E242", "1 values for 2 columns", 83)],
        },
        QueryFindingsTestCase {
            description: "IN with a sub-select of two columns (receipt: sub-select returns 2 columns)",
            sql: "SELECT 1 IN ( SELECT 1 , 2 )",
            expected_findings: &[("E243", "Sub-select returns 2 columns, expected 1", 0)],
        },
        QueryFindingsTestCase {
            description: "a scalar sub-select of two columns",
            sql: "SELECT ( SELECT 1 , 2 )",
            expected_findings: &[("E243", "Sub-select returns 2 columns, expected 1", 0)],
        },
        QueryFindingsTestCase {
            description: "the UPDATE target named again in a FROM join (receipt: target object/alias)",
            sql: "UPDATE t1 SET ( c1 ) = 1 FROM t1 JOIN t2 ON 1",
            expected_findings: &[(
                "E244",
                "The UPDATE target 't1' cannot be named again in FROM",
                30,
            )],
        },
        QueryFindingsTestCase {
            description: "the UPDATE target's alias given again to a FROM table",
            sql: "UPDATE t1 AS a SET c1 = 1 FROM t1 AS a",
            expected_findings: &[(
                "E244",
                "The UPDATE target 'a' cannot be named again in FROM",
                37,
            )],
        },
        QueryFindingsTestCase {
            description: "one column assigned a sub-select of two (receipt: 1 columns assigned 2 values)",
            sql: "UPDATE t1 SET ( c1 ) = ( SELECT 1 , 2 )",
            expected_findings: &[("E245", "1 columns assigned 2 values", 0)],
        },
        QueryFindingsTestCase {
            description: "LIKELIHOOD with the integer 1, which is in range but not a floating-point literal",
            sql: "SELECT LIKELIHOOD ( 1 , 1 )",
            expected_findings: &[("E246", LIKELIHOOD_MESSAGE, 7)],
        },
        QueryFindingsTestCase {
            description: "LIKELIHOOD with a negated literal, which SQLite reads as an expression",
            sql: "SELECT LIKELIHOOD ( 1 , -0.5 )",
            expected_findings: &[("E246", LIKELIHOOD_MESSAGE, 7)],
        },
        QueryFindingsTestCase {
            description: "OVER on a scalar built-in (receipt: abs() may not be used as a window function)",
            sql: "SELECT ( abs ( 1 ) FILTER ( WHERE 1 ) OVER ( ) )",
            expected_findings: &[("E247", "abs() may not be used as a window function", 0)],
        },
        QueryFindingsTestCase {
            description: "OVER on max with two arguments, the scalar form",
            sql: "SELECT max ( 1 , 2 ) OVER ( )",
            expected_findings: &[("E247", "max() may not be used as a window function", 0)],
        },
        QueryFindingsTestCase {
            description: "a wrong argument count in CREATE TABLE's AS query, which runs now",
            sql: "CREATE TABLE g AS SELECT abs ( 1 , 2 )",
            expected_findings: &[(
                "E240",
                "Invalid arity for function 'abs': got 2, expected 1",
                25,
            )],
        },
        QueryFindingsTestCase {
            description: "a wrong argument count in an EXISTS result list, which SQLite resolves",
            sql: "SELECT EXISTS ( SELECT abs ( 1 , 2 ) )",
            expected_findings: &[(
                "E240",
                "Invalid arity for function 'abs': got 2, expected 1",
                23,
            )],
        },
        QueryFindingsTestCase {
            description: "* with no FROM in an EXISTS body",
            sql: "SELECT EXISTS ( SELECT * )",
            expected_findings: &[("E241", "SELECT * reads no table without a FROM clause", 0)],
        },
        QueryFindingsTestCase {
            description: "a sub-select of two columns tested against a sub-select of one",
            sql: "SELECT ( SELECT 1 , 2 ) IN ( SELECT 1 )",
            expected_findings: &[("E243", "Sub-select returns 1 columns, expected 2", 0)],
        },
        QueryFindingsTestCase {
            description: "a wrong width in the WHERE of an EXISTS body, which SQLite codes",
            sql: "SELECT EXISTS ( SELECT 1 WHERE 1 IN ( SELECT 1 , 2 ) )",
            expected_findings: &[("E243", "Sub-select returns 2 columns, expected 1", 0)],
        },
        QueryFindingsTestCase {
            description: "a wrong-width IN beside a column under AND, which SQLite codes",
            sql: "SELECT c1 AND 1 IN ( SELECT 1 , 2 ) FROM t1",
            expected_findings: &[("E243", "Sub-select returns 2 columns, expected 1", 0)],
        },
        QueryFindingsTestCase {
            description: "a row value as a result column (receipt: row value misused)",
            sql: "SELECT ( ( 1 , 1 ) )",
            expected_findings: &[("E248", "A row value cannot be a result column", 0)],
        },
        QueryFindingsTestCase {
            description: "a base window no WINDOW clause defines (receipt: no such window)",
            sql: "SELECT COUNT ( * ) OVER ( w1 PARTITION BY 1 ) FROM t1",
            expected_findings: &[("E232", "Unknown named window 'w1'", 0)],
        },
        QueryFindingsTestCase {
            description: "a quoted window name, which does not name the bare window",
            sql: "SELECT count ( * ) OVER ( 'w1' ) FROM t1 WINDOW w1 AS ( )",
            expected_findings: &[("E232", "Unknown named window ''w1''", 0)],
        },
        QueryFindingsTestCase {
            description: "an undefined window in a sub-select beside a signed zero, which SQLite does not fold",
            sql: "SELECT -0 AND ( SELECT count ( * ) OVER w9 FROM t1 )",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
        QueryFindingsTestCase {
            description: "an undefined window in a sub-select beside OR 0, which SQLite compiles",
            sql: "SELECT 0 OR ( SELECT count ( * ) OVER w9 FROM t1 )",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
        QueryFindingsTestCase {
            description: "an undefined window in a CTE read through another CTE the query reads",
            sql: "WITH x AS ( SELECT count ( * ) OVER w9 AS y FROM t1 ) , z AS ( SELECT * FROM x ) SELECT 1 FROM z",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
        QueryFindingsTestCase {
            description: "an undefined window in a CTE a nested query reads through its own CTE",
            sql: "WITH x AS ( SELECT count ( * ) OVER w9 AS y FROM t1 ) \
                  SELECT 1 FROM ( WITH z AS ( SELECT * FROM X ) SELECT * FROM z )",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
        QueryFindingsTestCase {
            description: "an undefined window in a CTE read by IN",
            sql: "WITH x AS ( SELECT count ( * ) OVER w9 AS y FROM t1 ) SELECT 1 FROM t1 WHERE c1 IN x",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
        QueryFindingsTestCase {
            description: "a direct call over an undefined window beside AND 0, which SQLite still resolves",
            sql: "SELECT 0 AND count ( * ) OVER w9",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
        QueryFindingsTestCase {
            description: "an undefined window beside AND 0 whose side calls a function, which SQLite does not fold",
            sql: "SELECT 0 AND abs ( ( SELECT count ( * ) OVER w9 FROM t1 ) )",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
        QueryFindingsTestCase {
            description: "an undefined window beside AND 0 in arithmetic that calls a function",
            sql: "SELECT 0 AND ( 1 + abs ( 1 ) + ( SELECT count ( * ) OVER w9 FROM t1 ) )",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
        QueryFindingsTestCase {
            description: "an undefined window beside an AND 0 that calls a function, which is not folded",
            sql: "SELECT ( 0 AND abs ( 1 ) ) AND ( SELECT count ( * ) OVER w9 FROM t1 )",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
        QueryFindingsTestCase {
            description: "an undefined window after a function, AND 0",
            sql: "SELECT abs ( 1 ) AND 0 AND ( SELECT count ( * ) OVER w9 FROM t1 )",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
        QueryFindingsTestCase {
            description: "an undefined window beside AND 0 with LIKE, which SQLite calls as a function",
            sql: "SELECT 0 AND ( 'a' LIKE 'b' OR ( SELECT count ( * ) OVER w9 FROM t1 ) )",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
        QueryFindingsTestCase {
            description: "an undefined window beside AND 0 with GLOB",
            sql: "SELECT 0 AND ( 'a' GLOB 'b' OR ( SELECT count ( * ) OVER w9 FROM t1 ) )",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
        QueryFindingsTestCase {
            description: "an undefined window beside AND 0 with ->",
            sql: "SELECT 0 AND ( '{}' -> '$' OR ( SELECT count ( * ) OVER w9 FROM t1 ) )",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
        QueryFindingsTestCase {
            description: "an undefined window beside AND 0 with a call in an IN list",
            sql: "SELECT 0 AND ( 1 IN ( abs ( 1 ) ) OR ( SELECT count ( * ) OVER w9 FROM t1 ) )",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
        QueryFindingsTestCase {
            description: "an undefined window in a CTE read beside AND 0 and a function",
            sql: "WITH x AS ( SELECT count ( * ) OVER w9 FROM t1 ) \
                  SELECT 1 FROM t1 WHERE 0 AND abs ( 1 ) AND EXISTS ( SELECT 1 FROM x )",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
        QueryFindingsTestCase {
            description: "an undefined window in a CTE read beside AND 0 and LIKE",
            sql: "WITH x AS ( SELECT count ( * ) OVER w9 FROM t1 ) \
                  SELECT 1 FROM t1 WHERE 0 AND 'a' LIKE 'b' AND EXISTS ( SELECT 1 FROM x )",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
        QueryFindingsTestCase {
            description: "an undefined window beside 0_0, which SQLite does not read as the integer 0",
            sql: "SELECT 0_0 AND ( SELECT count ( * ) OVER w9 FROM t1 )",
            expected_findings: &[("E232", "Unknown named window 'w9'", 0)],
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            sqlite_findings(test_case.sql),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_neighbour_sqlite_3_54_1_accepts_when_checking_then_no_rule_is_found() {
    let test_cases = [
        QueryFindingsTestCase {
            description: "COUNT(*), which counts rows",
            sql: "SELECT COUNT ( * )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a function SQLite does not build in, whose arity is unknown",
            sql: "SELECT f1 ( 1 , 2 , 3 )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "* with a FROM",
            sql: "SELECT * FROM t1",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "DEFAULT VALUES with no column list",
            sql: "INSERT INTO t1 DEFAULT VALUES",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a SELECT as wide as the column list",
            sql: "INSERT INTO t1 ( c1 , c2 ) SELECT 1 , 2",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a row value tested against a sub-select of its width",
            sql: "SELECT ( 1 , 2 ) IN ( SELECT 1 , 2 )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a scalar sub-select of one column",
            sql: "SELECT ( SELECT 1 )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an aliased UPDATE target whose table FROM names again under its own name",
            sql: "UPDATE t1 AS a SET c1 = 1 FROM t1",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "the UPDATE target's table in FROM under another alias",
            sql: "UPDATE t1 SET c1 = 1 FROM t1 AS a",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "two columns assigned a sub-select of two",
            sql: "UPDATE t1 SET ( c1 , c2 ) = ( SELECT 1 , 2 )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a sub-select whose width only the schema gives is left to the engine",
            sql: "UPDATE t1 SET ( c1 ) = ( SELECT * FROM t1 )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "LIKELIHOOD with the floating-point literal 1.0",
            sql: "SELECT LIKELIHOOD ( 1 , 1.0 )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "LIKELIHOOD with a parenthesized floating-point literal",
            sql: "SELECT LIKELIHOOD ( 1 , ( 0.5 ) )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "OVER on max with one argument, the window form",
            sql: "SELECT max ( 1 ) OVER ( )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a view's query, which SQLite compiles only when the view is read",
            sql: "CREATE VIEW v AS SELECT abs ( 1 , 2 )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a trigger program, which SQLite compiles only when the trigger fires",
            sql: "CREATE TRIGGER tr AFTER INSERT ON t1 BEGIN UPDATE t2 SET c1 = 1 FROM t2 ; END",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a column default, which SQLite compiles only when it is used",
            sql: "CREATE TABLE g ( x , a DEFAULT ( likelihood ( 1 , 1 ) ) )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a CTE no query reads",
            sql: "WITH x AS ( SELECT ( 1 , 2 ) ) SELECT 1",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a sub-select of two columns in an EXISTS result list, which SQLite never codes",
            sql: "SELECT EXISTS ( SELECT ( SELECT 1 , 2 ) )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a wrong-width IN in an EXISTS result list",
            sql: "SELECT EXISTS ( SELECT 1 IN ( SELECT 1 , 2 ) )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a row value in a FROM sub-select's column nothing reads",
            sql: "SELECT y FROM ( SELECT ( 1 , 2 ) AS x , 1 AS y )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "another table given the UPDATE target's name as alias",
            sql: "UPDATE t1 SET c1 = 1 FROM t2 AS t1",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "the target table again, once with an alias equal to its name and once without",
            sql: "UPDATE t1 AS t1 SET c1 = 1 FROM t1",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "two sub-selects of the same width compared by IN",
            sql: "SELECT ( SELECT 1 , 2 ) IN ( SELECT 1 , 2 )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a named window no call uses",
            sql: "SELECT 1 WINDOW w AS ( ORDER BY abs ( 1 , 2 ) )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a row value in an UPDATE's FROM sub-select column nothing reads",
            sql: "UPDATE t1 SET c1 = 1 FROM ( SELECT ( 1 , 2 ) AS x , 1 AS y )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a wrong-width IN beside a constant AND, which SQLite folds away",
            sql: "SELECT 0 AND 1 IN ( SELECT 1 , 2 )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a wrong-width IN beside a constant OR",
            sql: "SELECT c1 FROM t1 WHERE 1 OR c1 IN ( SELECT 1 , 2 )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a wrong-width IN as an EXISTS body's sort key, which SQLite drops",
            sql: "SELECT EXISTS ( SELECT 1 FROM t1 ORDER BY c1 IN ( SELECT 1 , 2 ) )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "row values compared, which is a row context",
            sql: "SELECT ( 1 , 2 ) = ( 1 , 2 )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a window named in another ASCII case",
            sql: "SELECT count ( * ) OVER ( W1 ) FROM t1 WINDOW w1 AS ( )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a quoted window name defined with the same quotes",
            sql: "SELECT count ( * ) OVER ( 'w1' ) FROM t1 WINDOW 'w1' AS ( )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an undefined window in a view's query, compiled only when read",
            sql: "CREATE VIEW v9 AS SELECT count ( * ) OVER w9 FROM t1",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an undefined window in a sub-select beside AND 0, which SQLite drops uncompiled",
            sql: "SELECT 0 AND ( SELECT count ( * ) OVER w9 FROM t1 )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an undefined window in a sub-select whose AND chain folds to 0 from its far end",
            sql: "SELECT c1 AND ( SELECT count ( * ) OVER w9 FROM t1 ) AND 0x0 FROM t1",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an undefined window in a CTE no query reads",
            sql: "WITH x AS ( SELECT count ( * ) OVER w9 FROM t1 ) SELECT 1",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an undefined window in a CTE read only by a CTE no query reads",
            sql: "WITH x AS ( SELECT count ( * ) OVER w9 AS y FROM t1 ) , z AS ( SELECT * FROM x ) SELECT 1",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an undefined window in a CTE read only under AND 0",
            sql: "WITH x AS ( SELECT count ( * ) OVER w9 AS y FROM t1 ) \
                  SELECT 1 FROM t1 WHERE 0 AND EXISTS ( SELECT 1 FROM x )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an undefined window beside AND 0 whose side has COLLATE, CAST, CASE, = and a column, which SQLite folds",
            sql: "SELECT 0 AND ( 'a' COLLATE nocase = CAST ( 1 AS text ) \
                  OR CASE WHEN c1 THEN ( SELECT count ( * ) OVER w9 FROM t1 ) END ) FROM t1",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an undefined window beside AND 0 whose side calls a function only inside a sub-select",
            sql: "SELECT 0 AND ( ( SELECT abs ( 1 ) ) OR ( SELECT count ( * ) OVER w9 FROM t1 ) )",
            expected_findings: &[],
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            sqlite_findings(test_case.sql),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_sqlite_output_named_like_its_input_when_checking_grouping_then_the_name_reads_as_the_engine_reads_it()
 {
    let schema = typed_duckdb_shop_schema();
    let test_cases = [ShadowingTestCase {
        description: "SUM(quantity) AS quantity beside its input column",
        column: "quantity",
        expected_readings: ShadowingReadings {
            plain_names: None,
            order_expression: None,
            having: None,
            duplicate_order: None,
            equal_duplicate_order: None,
            duplicate_having: None,
            grouped_duplicate_order: None,
        },
    }];
    for test_case in test_cases {
        assert_eq!(
            shadowing_readings(
                &|sql| found_findings(sql, (Dialect::SQLite, &SQLITE, &schema)),
                test_case.column
            ),
            test_case.expected_readings,
            "{}",
            test_case.description
        );
    }
}
