use crate::databricks::profile::_helpers::case_names::marked_statement;
use crate::databricks::profile::tests::test_types::MarkTestCase;

#[test]
fn given_an_effect_statement_when_written_pending_then_only_the_schemas_and_catalogs_the_parser_reads_are_marked()
 {
    let test_cases = [
        MarkTestCase {
            description: "a schema the case creates is marked",
            statement: "CREATE SCHEMA s1",
            expected_marked: Ok("CREATE SCHEMA {{s1}}"),
        },
        MarkTestCase {
            description: "a column named s1 is no schema, and stays as written",
            statement: "CREATE TABLE s1.t1 (s1 INT)",
            expected_marked: Ok("CREATE TABLE {{s1}}.t1 (s1 INT)"),
        },
        MarkTestCase {
            description: "a column, a table alias and a column qualifier named s1 stay; the schema is marked",
            statement: "SELECT s1.s1 FROM s1.t1 AS s1",
            expected_marked: Ok("SELECT s1.s1 FROM {{s1}}.t1 AS s1"),
        },
        MarkTestCase {
            description: "a table named s1 is no schema",
            statement: "DESCRIBE TABLE s1",
            expected_marked: Ok("DESCRIBE TABLE s1"),
        },
        MarkTestCase {
            description: "the schema DESCRIBE SCHEMA reads is marked",
            statement: "DESCRIBE SCHEMA s1",
            expected_marked: Ok("DESCRIBE SCHEMA {{s1}}"),
        },
        MarkTestCase {
            description: "a quoted schema keeps its quotes",
            statement: "SHOW TABLES IN `s1`",
            expected_marked: Ok("SHOW TABLES IN `{{s1}}`"),
        },
        MarkTestCase {
            description: "the pattern of SHOW SCHEMAS naming the case's schema is marked as a string",
            statement: "SHOW SCHEMAS LIKE 's1'",
            expected_marked: Ok("SHOW SCHEMAS LIKE '{{s1}}'"),
        },
        MarkTestCase {
            description: "the pattern of SHOW TABLES names tables, not a schema",
            statement: "SHOW TABLES LIKE 's1'",
            expected_marked: Ok("SHOW TABLES LIKE 's1'"),
        },
        MarkTestCase {
            description: "a string value s1 stays",
            statement: "INSERT INTO t VALUES ('s1')",
            expected_marked: Ok("INSERT INTO t VALUES ('s1')"),
        },
        MarkTestCase {
            description: "a catalog and a schema are each marked",
            statement: "INSERT INTO c1.s1.t1 VALUES (1)",
            expected_marked: Ok("INSERT INTO {{c1}}.{{s1}}.t1 VALUES (1)"),
        },
        MarkTestCase {
            description: "the catalog CREATE CATALOG creates is marked",
            statement: "CREATE CATALOG c1",
            expected_marked: Ok("CREATE CATALOG {{c1}}"),
        },
        MarkTestCase {
            description: "a statement naming nothing of the case's own is unchanged",
            statement: "INSERT INTO t SELECT a FROM u",
            expected_marked: Ok("INSERT INTO t SELECT a FROM u"),
        },
        MarkTestCase {
            description: "text already holding a mark's opening is refused",
            statement: "INSERT INTO t VALUES ('{{s1}}')",
            expected_marked: Err(
                "`INSERT INTO t VALUES ('{{s1}}')` holds `{{`, which opens the recorder's marks",
            ),
        },
    ];
    for test_case in test_cases {
        let marked = marked_statement(test_case.statement);
        assert_eq!(
            marked.as_deref().map_err(String::as_str),
            test_case.expected_marked,
            "{}",
            test_case.description
        );
    }
}
