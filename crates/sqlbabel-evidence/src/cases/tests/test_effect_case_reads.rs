//! What an effect case reads back: the schemas and catalogs a case recording returned rows may reach, and the probes pending writes for a case that moves its schema.

use crate::cases::tests::helpers::{observed_problem_in, pending_effects_in};
use crate::cases::tests::test_types::{LoadTestCase, PendingProbeTestCase};

#[test]
fn given_clickhouse_effects_when_loading_then_setup_statements_and_probes_stay_local() {
    let test_cases = [
        PendingProbeTestCase {
            description: "the probe reads every row in a deterministic order",
            with: r#"tags = ["effect"]
setup = ["CREATE TABLE items (id Int32) ENGINE = Memory"]
[case.effect]
statements = ["INSERT INTO items VALUES (7), (12)"]
state = [{ table = "items" }]"#,
            expected_effect: Ok((
                &["INSERT INTO items VALUES (7), (12)"],
                &["SELECT * FROM `items` ORDER BY ALL"],
            )),
        },
        PendingProbeTestCase {
            description: "setup cannot use a remote engine",
            with: r#"tags = ["effect"]
setup = ["CREATE TABLE items (id Int32) ENGINE = URL('https://example.com', CSV)"]
[case.effect]
statements = ["INSERT INTO items VALUES (7)"]
state = [{ table = "items" }]"#,
            expected_effect: Err("outside the local ClickHouse effect scope"),
        },
        PendingProbeTestCase {
            description: "an operation cannot qualify a table with another database",
            with: r#"tags = ["effect"]
[case.effect]
statements = ["DROP TABLE archive.items"]
state = [{ catalogue = "tables" }]"#,
            expected_effect: Err("outside the local ClickHouse effect scope"),
        },
        PendingProbeTestCase {
            description: "the state reader cannot qualify a table either",
            with: r#"tags = ["effect"]
[case.effect]
statements = ["INSERT INTO items VALUES (7)"]
state = [{ table = "archive.items" }]"#,
            expected_effect: Err("needs an unqualified table"),
        },
    ];
    for test_case in test_cases {
        let observed = pending_effects_in(
            "clickhouse",
            (
                "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
                test_case.with,
            ),
            test_case.expected_effect.err(),
        )
        .map(|effects| {
            effects
                .into_iter()
                .map(|effect| (effect.statements, effect.probes))
                .collect::<Vec<_>>()
        });
        let owned = |items: &[&str]| {
            items
                .iter()
                .map(|item| (*item).to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            observed,
            test_case
                .expected_effect
                .map(|(statements, probes)| vec![(owned(statements), owned(probes))])
                .map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_databricks_effect_case_recording_returned_rows_when_loading_then_it_reaches_only_its_own_schemas_and_catalogs()
 {
    let test_cases = [
        LoadTestCase {
            description: "the rows SHOW SCHEMAS returns, through a pattern naming the schema the case creates, are recorded",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"SHOW SCHEMAS LIKE 's1'\", \"INSERT INTO t VALUES (1)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a table of a schema the case creates may be named with its schema",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE SCHEMA s1\", \"CREATE TABLE s1.u (s1 INT)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT s1 FROM s1.u\", \"DESCRIBE TABLE s1.u\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a pattern matching more than the schema the case creates lists other runs' schemas",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"SHOW SCHEMAS LIKE 's*'\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("without a pattern naming exactly one the case creates"),
        },
        LoadTestCase {
            description: "SHOW SCHEMAS without a pattern lists the workspace's schemas",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"SHOW SCHEMAS\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("without a pattern naming exactly one the case creates"),
        },
        LoadTestCase {
            description: "SHOW CATALOGS through a pattern naming the catalog the case creates is recorded",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE CATALOG c1\"]\n\n[case.effect]\nstatements = [\"SHOW CATALOGS LIKE 'c1'\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a schema the case does not create is outside it",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"SHOW TABLES IN s2\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema or catalog `s2`"),
        },
        LoadTestCase {
            description: "a schema named otherwise than s<n> is never the case's own",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SHOW TABLES IN other\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema or catalog `other`"),
        },
        LoadTestCase {
            description: "a table qualified by a schema the case does not create is outside it",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"INSERT INTO s2.t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema `s2`"),
        },
        LoadTestCase {
            description: "SHOW in a case not recording the rows it returns would count only its outcome",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SHOW TABLES\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "which only a statement under test of a case recording the rows it returns may run",
            ),
        },
        LoadTestCase {
            description: "SHOW in the setup returns rows nothing records",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"SHOW TABLES\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "which only a statement under test of a case recording the rows it returns may run",
            ),
        },
        LoadTestCase {
            description: "a column qualified by a schema the case creates would stop resolving once the recorder renames the schema",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE SCHEMA s1\", \"CREATE TABLE s1.u (a INT)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT s1.u.a FROM s1.u\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "qualifies a column with `s1`, a schema or catalog the case creates",
            ),
        },
        LoadTestCase {
            description: "a column qualified by a catalog the case creates is refused at its first qualifier",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE CATALOG c1\", \"CREATE SCHEMA c1.s1\", \"CREATE TABLE c1.s1.u (a INT)\"]\n\n[case.effect]\nstatements = [\"UPDATE c1.s1.u SET a = c1.s1.u.a + 1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "qualifies a column with `c1`, a schema or catalog the case creates",
            ),
        },
        LoadTestCase {
            description: "a two-part column qualified by a table alias named like the case's schema still passes",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE SCHEMA s1\", \"CREATE TABLE s1.u (a INT)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT s1.a FROM s1.u AS s1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a struct field read through a table's column is no schema qualifier",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE TABLE u (b STRUCT<c: INT>)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT u.b.c FROM u\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "DESCRIBE SCHEMA of the schema the case creates, its owner and location normalised in the receipt",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"DESCRIBE SCHEMA EXTENDED s1\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "DESCRIBE EXTENDED reads the table's owner and storage",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"DESCRIBE TABLE EXTENDED t\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("or describes a table extended"),
        },
        LoadTestCase {
            description: "SHOW FUNCTIONS lists objects outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SHOW FUNCTIONS\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("shows FUNCTIONS, outside the case's own objects"),
        },
        LoadTestCase {
            description: "a schema created at a location reaches outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE SCHEMA s1 LOCATION '/x'\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "creates a schema with a location, which reaches outside the case",
            ),
        },
        LoadTestCase {
            description: "a statement holding the recorder's mark is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a STRING)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES ('{{s1}}')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("opens the recorder's marks"),
        },
        LoadTestCase {
            description: "an effect case gives `order` only for the rows it records",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\norder = \"ordered\"\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "only an effect case recording the rows its statements return gives their `order`",
            ),
        },
        LoadTestCase {
            description: "DESCRIBE QUERY returns its columns in order, which the case declares",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\norder = \"ordered\"\nsetup = [\"CREATE TABLE t (a INT, b STRING)\"]\n\n[case.effect]\nstatements = [\"DESCRIBE QUERY SELECT b, a FROM t\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "SHOW USER FUNCTIONS lists the functions of the case's schema",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE FUNCTION f(a INT) RETURNS INT RETURN a + 1\"]\n\n[case.effect]\nstatements = [\"SHOW USER FUNCTIONS\", \"INSERT INTO t VALUES (1)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "SHOW FUNCTIONS lists every built-in of the warehouse's release",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SHOW FUNCTIONS\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("shows FUNCTIONS, outside the case's own objects"),
        },
        LoadTestCase {
            description: "DESCRIBE FUNCTION of the case's function, its catalog text normalised in the receipt",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE FUNCTION f(a INT) RETURNS INT RETURN a + 1\"]\n\n[case.effect]\nstatements = [\"DESC FUNCTION EXTENDED f\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "SHOW USER FUNCTIONS of a qualified name lists another schema's functions",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SHOW USER FUNCTIONS other.g\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("through a qualified name or a dotted pattern"),
        },
        LoadTestCase {
            description: "SHOW USER FUNCTIONS through a dotted pattern lists another schema's functions",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SHOW USER FUNCTIONS LIKE 'other.*'\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("through a qualified name or a dotted pattern"),
        },
        LoadTestCase {
            description: "SHOW USER FUNCTIONS through a pattern without a schema lists the case's functions",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE FUNCTION f(a INT) RETURNS INT RETURN a + 1\"]\n\n[case.effect]\nstatements = [\"SHOW USER FUNCTIONS LIKE 'f*'\", \"INSERT INTO t VALUES (1)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "SET QUERY_TAGS read by a statement under test records the case's own tags",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SET QUERY_TAGS['k'] = 'v'\", \"SET QUERY_TAGS\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "SET in a case recording returned rows would record every warehouse setting",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SET -v\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("or lists the settings in one"),
        },
        LoadTestCase {
            description: "DESCRIBE SCHEMA of a schema the case does not create is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"DESCRIBE SCHEMA other\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema or catalog `other`"),
        },
        LoadTestCase {
            description: "DESCRIBE CATALOG of a catalog the case does not create is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"DESCRIBE CATALOG main\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema or catalog `main`"),
        },
        LoadTestCase {
            description: "DESCRIBE CATALOG of the catalog the case creates stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE CATALOG c1\"]\n\n[case.effect]\nstatements = [\"DESCRIBE CATALOG c1\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "DESCRIBE FUNCTION of a function the case does not create is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"DESCRIBE FUNCTION g\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("describes a function other than one the case creates"),
        },
        LoadTestCase {
            description: "SHOW TABLE EXTENDED of the case's tables stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SHOW TABLE EXTENDED LIKE 't'\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "SHOW TABLE EXTENDED IN a schema the case does not create is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SHOW TABLE EXTENDED IN other LIKE 't'\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema or catalog `other`"),
        },
        LoadTestCase {
            description: "SHOW CREATE TABLE of the case's table stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SHOW CREATE TABLE t\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "SHOW CREATE TABLE of another schema's table is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SHOW CREATE TABLE other.t\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema `other`"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            observed_problem_in(
                "databricks",
                (test_case.replace, test_case.with),
                test_case.expected_problem
            )
            .as_deref(),
            test_case.expected_problem,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_databricks_effect_case_running_use_when_pending_then_its_probes_read_the_case_schema_by_name()
 {
    let test_cases = [
        PendingProbeTestCase {
            description: "without USE, probes read the session's schema, which is the case's",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }, { catalogue = \"tables\" }]",
            expected_effect: Ok((
                &["INSERT INTO t VALUES (1)"],
                &[
                    "SELECT * FROM t ORDER BY ALL",
                    "SELECT CASE table_type WHEN 'VIEW' THEN 'view' ELSE 'table' END AS kind, table_name AS name, comment FROM information_schema.tables WHERE table_schema = current_schema() ORDER BY 1, 2",
                ],
            )),
        },
        PendingProbeTestCase {
            description: "after USE, probes name the case's schema, which the recorder fills in",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\", \"USE SCHEMA s1\"]\nstate = [{ table = \"t\" }, { catalogue = \"tables\" }]",
            expected_effect: Ok((
                &["INSERT INTO t VALUES (1)", "USE SCHEMA {{s1}}"],
                &[
                    "SELECT * FROM {{case_schema}}.t ORDER BY ALL",
                    "SELECT CASE table_type WHEN 'VIEW' THEN 'view' ELSE 'table' END AS kind, table_name AS name, comment FROM information_schema.tables WHERE table_schema = '{{case_schema}}' ORDER BY 1, 2",
                ],
            )),
        },
        PendingProbeTestCase {
            description: "a schema the case creates is marked inside BEGIN ATOMIC and inside an EXECUTE IMMEDIATE literal, and USE there qualifies the probes too",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"BEGIN ATOMIC CREATE SCHEMA s1; CREATE TABLE s1.u (a INT); END\", \"EXECUTE IMMEDIATE \\\"INSERT INTO s1.u VALUES (1)\\\"\", \"EXECUTE IMMEDIATE 'USE SCHEMA s1'\"]\nstate = [{ table = \"t\" }]",
            expected_effect: Ok((
                &[
                    "BEGIN ATOMIC CREATE SCHEMA {{s1}}; CREATE TABLE {{s1}}.u (a INT); END",
                    "EXECUTE IMMEDIATE \"INSERT INTO {{s1}}.u VALUES (1)\"",
                    "EXECUTE IMMEDIATE 'USE SCHEMA {{s1}}'",
                ],
                &["SELECT * FROM {{case_schema}}.t ORDER BY ALL"],
            )),
        },
        PendingProbeTestCase {
            description: "after USE CATALOG of the case's catalog, probes name the home catalog and the case's schema, and ANALYZE TABLES IN marks its schema",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE CATALOG c1\", \"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"ANALYZE TABLES IN s1 COMPUTE STATISTICS\", \"SET CATALOG 'c1'\"]\nreturning = true\nstate = [{ table = \"t\" }, { catalogue = \"tables\" }]",
            expected_effect: Ok((
                &[
                    "ANALYZE TABLES IN {{s1}} COMPUTE STATISTICS",
                    "SET CATALOG '{{c1}}'",
                ],
                &[
                    "SELECT * FROM {{home_catalog}}.{{case_schema}}.t ORDER BY ALL",
                    "SELECT CASE table_type WHEN 'VIEW' THEN 'view' ELSE 'table' END AS kind, table_name AS name, comment FROM {{home_catalog}}.information_schema.tables WHERE table_schema = '{{case_schema}}' ORDER BY 1, 2",
                ],
            )),
        },
        PendingProbeTestCase {
            description: "a literal escaping a quote cannot carry a mark the recorder rewrites",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE SCHEMA s1\", \"CREATE TABLE s1.u (a STRING)\"]\n\n[case.effect]\nstatements = [\"EXECUTE IMMEDIATE 'INSERT INTO s1.u VALUES (\\\\'x\\\\')'\"]\nstate = [{ table = \"t\" }]",
            expected_effect: Err("inside a literal that escapes characters"),
        },
    ];
    for test_case in test_cases {
        let owned = |items: &[&str]| {
            items
                .iter()
                .map(|item| (*item).to_owned())
                .collect::<Vec<_>>()
        };
        let observed = pending_effects_in(
            "databricks",
            (
                "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
                test_case.with,
            ),
            test_case.expected_effect.err(),
        )
        .map(|effects| {
            effects
                .into_iter()
                .next()
                .map(|effect| (effect.statements, effect.probes))
        });
        assert_eq!(
            observed,
            test_case
                .expected_effect
                .map(|(statements, probes)| Some((owned(statements), owned(probes))))
                .map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_copy_effects_when_loading_then_only_local_tables_are_allowed() {
    let test_cases = [
        LoadTestCase {
            description: "Snowflake accepts a local clone and swap",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u CLONE t\", \"ALTER TABLE t SWAP WITH u\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "Snowflake rejects a clone from another schema",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u CLONE other.t\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("outside the local table and view grammar"),
        },
        LoadTestCase {
            description: "Snowflake rejects a swap into another schema",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"ALTER TABLE t SWAP WITH other.u\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("outside the local table and view grammar"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            observed_problem_in(
                "snowflake",
                (test_case.replace, test_case.with),
                test_case.expected_problem
            )
            .as_deref(),
            test_case.expected_problem,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_sequence_when_pending_then_the_increment_column_is_quoted() {
    let test_cases = [PendingProbeTestCase {
        description: "INCREMENT is a keyword in the statement but a column in the probe",
        with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE SEQUENCE s INCREMENT = 3\"]\nstate = [{ catalogue = \"sequences\", names = [\"s\"] }]",
        expected_effect: Ok((
            &["CREATE SEQUENCE s INCREMENT = 3"],
            &[
                "SELECT LOWER(sequence_name) AS name, \"START_VALUE\", \"INCREMENT\", \"NEXT_VALUE\", \"ORDERED\", \"COMMENT\" FROM information_schema.sequences WHERE sequence_schema = CURRENT_SCHEMA() AND LOWER(sequence_name) IN ('s') ORDER BY 1",
            ],
        )),
    }];
    for test_case in test_cases {
        let effects = pending_effects_in(
            "snowflake",
            (
                "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
                test_case.with,
            ),
            None,
        )
        .expect("the sequence case loads");
        assert_eq!(
            effects[0].statements,
            test_case.expected_effect.expect("valid effect").0,
            "{}",
            test_case.description
        );
        assert_eq!(
            effects[0].probes,
            test_case.expected_effect.expect("valid effect").1,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_effects_when_loading_then_metadata_is_local_and_transactions_balance() {
    let test_cases = [
        LoadTestCase {
            description: "A local stage can be read before and after copying files",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE STAGE inbox\", \"CREATE STAGE archive\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"COPY FILES INTO @archive FROM @inbox\"]\nstate = [{ catalogue = \"stage_rows\", table = \"archive\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "A copy cannot remove files outside its own schema",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE STAGE inbox\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"REMOVE @other.inbox/rows\"]\nstate = [{ catalogue = \"stage_rows\", table = \"inbox\" }]",
            expected_problem: Some("outside the local table and view grammar"),
        },
        LoadTestCase {
            description: "Local file formats and stages can be observed by name",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE FILE FORMAT csv_in TYPE = CSV\", \"CREATE STAGE inbox\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"ALTER FILE FORMAT csv_in SET FIELD_DELIMITER = '|'\", \"ALTER STAGE inbox RENAME TO archive\"]\nstate = [{ catalogue = \"file_formats\", names = [\"csv_in\"] }, { catalogue = \"stages\", names = [\"inbox\", \"archive\"] }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "A case cannot supply an arbitrary stage URL",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE STAGE inbox URL = 's3://example/other'\"]\nstate = [{ catalogue = \"stages\", names = [\"inbox\"] }]",
            expected_problem: Some("outside the local table and view grammar"),
        },
        LoadTestCase {
            description: "Snowflake can observe a named local key, sequence and comment",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"ALTER TABLE t ADD CONSTRAINT t_key PRIMARY KEY (i)\", \"COMMENT ON COLUMN t.i IS 'item'\", \"CREATE SEQUENCE s INCREMENT = 3\"]\nstate = [{ catalogue = \"constraints\", table = \"t\", names = [\"t_key\"] }, { catalogue = \"comments\", table = \"t\" }, { catalogue = \"sequences\", names = [\"s\"] }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "Snowflake cannot write a column comment outside the case schema",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"COMMENT ON COLUMN other.t.i IS 'item'\"]\nstate = [{ catalogue = \"comments\", table = \"t\" }]",
            expected_problem: Some("outside the local table and view grammar"),
        },
        LoadTestCase {
            description: "A rollback may precede a fresh transaction",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"BEGIN\", \"INSERT INTO t VALUES (1)\", \"ROLLBACK\", \"START TRANSACTION\", \"DELETE FROM t WHERE i = 2\", \"COMMIT\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "BEGIN TRANSACTION accepts a local update",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"BEGIN TRANSACTION\", \"UPDATE t SET i = 2 WHERE i = 1\", \"COMMIT\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "An unfinished transaction would leak into the probes",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"BEGIN\", \"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("close the transaction"),
        },
        LoadTestCase {
            description: "Transactions cannot nest",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"BEGIN\", \"BEGIN\", \"ROLLBACK\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("outside the local table and view grammar"),
        },
        LoadTestCase {
            description: "A commit needs a transaction",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"COMMIT\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("outside the local table and view grammar"),
        },
        LoadTestCase {
            description: "DDL would implicitly commit",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"BEGIN\", \"DROP TABLE t\", \"COMMIT\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("outside the local table and view grammar"),
        },
        LoadTestCase {
            description: "A transaction cannot reach another schema",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"BEGIN\", \"DELETE FROM other.t WHERE i = 2\", \"COMMIT\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("outside the local table and view grammar"),
        },
        LoadTestCase {
            description: "A boundary cannot hide a second statement",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"BEGIN; DELETE FROM t WHERE i = 2\", \"ROLLBACK\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("outside the local table and view grammar"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            observed_problem_in(
                "snowflake",
                (test_case.replace, test_case.with),
                test_case.expected_problem
            )
            .as_deref(),
            test_case.expected_problem,
            "{}",
            test_case.description
        );
    }
}
