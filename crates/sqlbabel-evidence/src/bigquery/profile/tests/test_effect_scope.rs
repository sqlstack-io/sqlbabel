//! The scope of a BigQuery effect case: what it may run and name before the recorder runs it on live datasets.

use crate::bigquery::profile::main::bigquery_evidence::bigquery_evidence;
use crate::bigquery::profile::tests::test_types::EffectScopeTestCase;
use crate::cases::models::CaseDefinition;
use crate::dialects::types::EvidenceProfile;

#[test]
fn given_a_bigquery_effect_case_when_checking_its_scope_then_only_the_default_dataset_and_its_own_are_reached()
 {
    let test_cases = [
        EffectScopeTestCase {
            description: "DDL, DML, MERGE and a transaction over the default dataset and a dataset the case creates stay inside it",
            setup: &[
                "CREATE TABLE t (a INT64, b STRING)",
                "CREATE SCHEMA s2",
                "CREATE TABLE s2.u (a INT64, c STRING) OPTIONS (description = 'u')",
            ],
            statements: &[
                "BEGIN",
                "UPDATE t SET b = u.c FROM s2.u AS u WHERE t.a = u.a",
                "COMMIT",
                "MERGE t USING s2.u AS u ON t.a = u.a WHEN NOT MATCHED THEN INSERT (a, b) VALUES (u.a, u.c)",
                "INSERT INTO main.t (a) VALUES (SAFE.LOG(10, 2) > 0)",
                "ALTER TABLE t SET OPTIONS (description = 'x')",
                "DROP SCHEMA s2 CASCADE",
            ],
            expected_problem: None,
        },
        EffectScopeTestCase {
            description: "a statement the parser does not read whole is refused",
            setup: &[],
            statements: &["INSERT INTO t VALUES (1"],
            expected_problem: Some("does not read `INSERT INTO t VALUES (1` as one whole statement"),
        },
        EffectScopeTestCase {
            description: "two statements in one are refused",
            setup: &[],
            statements: &["INSERT INTO t (a) VALUES (1); DROP TABLE t"],
            expected_problem: Some("as one whole statement"),
        },
        EffectScopeTestCase {
            description: "a table named with its project is refused",
            setup: &[],
            statements: &["INSERT INTO t (a) SELECT a FROM `proj.main.t`"],
            expected_problem: Some("names a project"),
        },
        EffectScopeTestCase {
            description: "a dataset dropped with its project is refused",
            setup: &[],
            statements: &["DROP SCHEMA IF EXISTS proj.s2"],
            expected_problem: Some("names a project"),
        },
        EffectScopeTestCase {
            description: "a function of a project is refused",
            setup: &[],
            statements: &["INSERT INTO t (a) VALUES (`proj.main.f`(1))"],
            expected_problem: Some("calls a function of a project"),
        },
        EffectScopeTestCase {
            description: "a table of a dataset the case does not create is refused",
            setup: &[],
            statements: &["DELETE FROM other.t WHERE TRUE"],
            expected_problem: Some("names the dataset `other`"),
        },
        EffectScopeTestCase {
            description: "a dataset the case does not create is not dropped",
            setup: &[],
            statements: &["DROP SCHEMA other CASCADE"],
            expected_problem: Some("names the dataset `other`"),
        },
        EffectScopeTestCase {
            description: "INFORMATION_SCHEMA is a dataset the case does not create",
            setup: &[],
            statements: &["INSERT INTO t (b) SELECT table_name FROM INFORMATION_SCHEMA.TABLES"],
            expected_problem: Some("names the dataset `INFORMATION_SCHEMA`"),
        },
        EffectScopeTestCase {
            description: "a function of a dataset the case does not create is refused",
            setup: &[],
            statements: &["INSERT INTO t (a) VALUES (other.f(1))"],
            expected_problem: Some("names the dataset `other`"),
        },
        EffectScopeTestCase {
            description: "EXECUTE IMMEDIATE is not on the allow-list",
            setup: &[],
            statements: &["EXECUTE IMMEDIATE 'DROP SCHEMA other CASCADE'"],
            expected_problem: Some("is a execute_immediate statement"),
        },
        EffectScopeTestCase {
            description: "an external table is not on the allow-list",
            setup: &["CREATE EXTERNAL TABLE e OPTIONS (format = 'CSV', uris = ['gs://b/x'])"],
            statements: &["INSERT INTO t (a) VALUES (1)"],
            expected_problem: Some("acts on a EXTERNAL TABLE object"),
        },
        EffectScopeTestCase {
            description: "a materialized view is not on the allow-list",
            setup: &[],
            statements: &["CREATE MATERIALIZED VIEW m AS SELECT 1 AS a"],
            expected_problem: Some("creates a materialized view"),
        },
        EffectScopeTestCase {
            description: "a query parameter is refused",
            setup: &[],
            statements: &["INSERT INTO t (a) VALUES (@x)"],
            expected_problem: Some("reads a parameter or system variable"),
        },
        EffectScopeTestCase {
            description: "a system variable is refused",
            setup: &[],
            statements: &["INSERT INTO t (b) VALUES (@@dataset_id)"],
            expected_problem: Some("reads a parameter or system variable"),
        },
        EffectScopeTestCase {
            description: "time travel reads a table before the case made it",
            setup: &[],
            statements: &["INSERT INTO t SELECT * FROM t FOR SYSTEM_TIME AS OF CURRENT_TIMESTAMP()"],
            expected_problem: Some("reads a table as of another time"),
        },
        EffectScopeTestCase {
            description: "EXTERNAL_QUERY reads another database",
            setup: &[],
            statements: &["INSERT INTO t SELECT * FROM EXTERNAL_QUERY('c', 'SELECT 1')"],
            expected_problem: Some("calls EXTERNAL_QUERY"),
        },
        EffectScopeTestCase {
            description: "an ML function reaches a model",
            setup: &[],
            statements: &["INSERT INTO t SELECT * FROM ML.PREDICT(MODEL m, TABLE t)"],
            expected_problem: Some("calls ML.PREDICT"),
        },
        EffectScopeTestCase {
            description: "a remote function reaches a connection",
            setup: &[],
            statements: &[
                "CREATE FUNCTION f(x INT64) RETURNS INT64 REMOTE WITH CONNECTION `p.us.c` OPTIONS (endpoint = 'https://x')",
            ],
            expected_problem: Some("uses REMOTE"),
        },
        EffectScopeTestCase {
            description: "a JavaScript library is an option other than a description",
            setup: &[],
            statements: &[
                "CREATE TEMP FUNCTION f(x FLOAT64) RETURNS FLOAT64 LANGUAGE js OPTIONS (library = ['gs://b/x.js']) AS 'return x'",
            ],
            expected_problem: Some("sets the option `library`"),
        },
        EffectScopeTestCase {
            description: "a dataset's location is an option other than a description",
            setup: &["CREATE SCHEMA s2 OPTIONS (location = 'EU')"],
            statements: &["DROP SCHEMA s2"],
            expected_problem: Some("sets the option `location`"),
        },
        EffectScopeTestCase {
            description: "a table's encryption key is an option other than a description",
            setup: &[],
            statements: &["CREATE TABLE t2 (a INT64) OPTIONS (kms_key_name = 'k')"],
            expected_problem: Some("sets the option `kms_key_name`"),
        },
        EffectScopeTestCase {
            description: "an ALTER setting an option other than a description is refused",
            setup: &["CREATE TABLE t (a INT64)"],
            statements: &["ALTER TABLE t SET OPTIONS (expiration_timestamp = TIMESTAMP '2030-01-01')"],
            expected_problem: Some("sets the option `expiration_timestamp`"),
        },
    ];

    for test_case in test_cases {
        let case: CaseDefinition = toml::from_str(&format!(
            "id = \"e001\"\ndescription = \"d\"\ncolumns = []\nrows = []\ntags = [\"effect\"]\nsetup = {}\n\n[effect]\nstatements = {}\nstate = [{{ table = \"t\" }}]",
            toml_list(test_case.setup),
            toml_list(test_case.statements)
        ))
        .expect("the case parses");
        let problems = bigquery_evidence().effect_problems("case", &case);
        match test_case.expected_problem {
            None => assert_eq!(problems, Vec::<String>::new(), "{}", test_case.description),
            Some(fragment) => assert!(
                problems.iter().any(|problem| problem.contains(fragment)),
                "{}: expected `{fragment}` in {problems:?}",
                test_case.description
            ),
        }
    }
}

fn toml_list(items: &[&str]) -> String {
    let quoted: Vec<String> = items
        .iter()
        .map(|item| serde_json::to_string(item).expect("a string serialises"))
        .collect();
    format!("[{}]", quoted.join(", "))
}
