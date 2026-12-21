//! How the form links account for a key a whole-statement refusal names: a link of its own or a declaration that it names no form, never both or neither.

use std::collections::BTreeSet;

use crate::databricks::analysis::main::analyze_effect::analyze_effect;
use crate::databricks::conversion::tests::helpers::{FORM_LINKS, accounts_once};
use crate::databricks::conversion::tests::test_types::{
    EffectConstructTestCase, KeyConstantsTestCase, RefusalKeysTestCase, StatementKeyTestCase,
};
use crate::databricks::statement_keys::constants::TABLE_PROPERTY_KEYS;
use crate::databricks::statement_keys::main::_refusal_keys::refusal_keys;

/// The one file every Databricks statement key is spelled in.
const KEY_CONSTANTS: &str = include_str!("../../statement_keys/constants.rs");

#[test]
fn given_a_refused_statement_key_when_checking_the_form_links_then_exactly_one_link_or_no_form_entry_accounts_for_it()
 {
    let test_cases = [
        StatementKeyTestCase {
            description: "a link of the key alone accounts for it",
            links: "[[link]]\nconstructs = [\"syntax:stmt_x\"]\nforms = [\"db.x\"]\n",
            key: "syntax:stmt_x",
            expected_accounted: true,
        },
        StatementKeyTestCase {
            description: "a no_form entry listing the key among others accounts for it",
            links: "[[no_form]]\nconstructs = [\"node:y\", \"syntax:stmt_x\"]\nreason = \"r\"\n",
            key: "syntax:stmt_x",
            expected_accounted: true,
        },
        StatementKeyTestCase {
            description: "a key with neither a link nor a no_form entry is not accounted for, though similar keys are",
            links: "[[link]]\nconstructs = [\"syntax:stmt_x_y\"]\nforms = [\"db.x\"]\n\n[[no_form]]\nconstructs = [\"syntax:stmt_xy\"]\nreason = \"r\"\n",
            key: "syntax:stmt_x",
            expected_accounted: false,
        },
        StatementKeyTestCase {
            description: "a link that needs another construct too does not account for the key alone",
            links: "[[link]]\nconstructs = [\"syntax:stmt_x\", \"node:y\"]\nforms = [\"db.x\"]\n",
            key: "syntax:stmt_x",
            expected_accounted: false,
        },
        StatementKeyTestCase {
            description: "a key both linked and declared to name no form is not accounted for once",
            links: "[[no_form]]\nconstructs = [\"syntax:stmt_x\"]\nreason = \"r\"\n\n[[link]]\nconstructs = [\"syntax:stmt_x\"]\nforms = [\"db.x\"]\n",
            key: "syntax:stmt_x",
            expected_accounted: false,
        },
        StatementKeyTestCase {
            description: "a key named only in another section, such as within, is not accounted for",
            links: "[[within]]\nconstructs = [\"syntax:stmt_x\"]\nforms = [\"db.x\"]\n",
            key: "syntax:stmt_x",
            expected_accounted: false,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            accounts_once(test_case.links, test_case.key),
            test_case.expected_accounted,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_every_key_a_refusal_can_name_when_checking_the_form_links_then_each_is_accounted_for_once()
{
    let test_cases = [
        RefusalKeysTestCase {
            description: "every key in refusal_keys has a form link or a no_form entry",
            added_keys: &[],
            expected_unaccounted: &[],
        },
        RefusalKeysTestCase {
            description: "a key added to a table with neither a link nor a no_form entry fails",
            added_keys: &["stmt_set_new_setting"],
            expected_unaccounted: &["stmt_set_new_setting"],
        },
        RefusalKeysTestCase {
            description: "a key added that the links already account for passes",
            added_keys: &["stmt_set_max_file_partition_bytes", "time_literal"],
            expected_unaccounted: &[],
        },
    ];
    let links: String = std::fs::read_to_string(FORM_LINKS).expect("Databricks form links read");
    for test_case in test_cases {
        let keys: BTreeSet<&str> = refusal_keys()
            .into_iter()
            .chain(test_case.added_keys.iter().copied())
            .collect();
        let unaccounted: Vec<&str> = keys
            .into_iter()
            .filter(|key| !accounts_once(&links, &format!("syntax:{key}")))
            .collect();
        assert_eq!(
            unaccounted, test_case.expected_unaccounted,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_the_statement_key_constants_when_collecting_refusal_keys_then_every_key_but_a_table_property_is_collected()
 {
    let test_cases = [
        KeyConstantsTestCase {
            description: "every stmt_ key the constants spell is a refusal key or a CREATE TABLE property's",
            constants: KEY_CONSTANTS,
            expected_missing: &[],
        },
        KeyConstantsTestCase {
            description: "a key a new table adds without collecting it is missing",
            constants: "pub const NEW_KEYS: &[(&str, &str)] = &[(\"NEW\", \"stmt_set_new_setting\")];",
            expected_missing: &["stmt_set_new_setting"],
        },
    ];
    let collected: BTreeSet<&str> = refusal_keys()
        .into_iter()
        .chain(TABLE_PROPERTY_KEYS.iter().map(|(_, key)| *key))
        .collect();
    for test_case in test_cases {
        let missing: Vec<&str> = test_case
            .constants
            .split('"')
            .filter(|text| text.starts_with("stmt_"))
            .filter(|key| !collected.contains(key))
            .collect();
        assert_eq!(
            missing, test_case.expected_missing,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_statement_refused_whole_when_converted_then_its_refusal_names_its_own_statement_key() {
    let test_cases = [
        EffectConstructTestCase {
            description: "a SET of a setting that is a form of its own names that setting's key",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET ANSI_MODE = FALSE",
                "INSERT INTO t SELECT a + 1, b FROM t",
            ],
            expected_key: "syntax:stmt_set_ansi_mode",
        },
        EffectConstructTestCase {
            description: "the spelling a SQL warehouse rejects names its own key",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["SET MAX_PARTITION_BYTES = 64mb"],
            expected_key: "syntax:stmt_set_max_partition_bytes",
        },
        EffectConstructTestCase {
            description: "unsetting a query tag the session does not hold names the tag setting's key",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["SET QUERY_TAGS['k'] = UNSET"],
            expected_key: "syntax:stmt_set_query_tags",
        },
        EffectConstructTestCase {
            description: "SET TIME ZONE LOCAL names the time zone's key, not the SET",
            setup: &[
                "CREATE TABLE t (a INT NOT NULL, b STRING)",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &["SET TIME ZONE LOCAL"],
            expected_key: "syntax:stmt_set_time_zone",
        },
        EffectConstructTestCase {
            description: "EXECUTE IMMEDIATE with USING names its own key, not the utility statement",
            setup: &[
                "CREATE TABLE t (a INT NOT NULL, b STRING)",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &["EXECUTE IMMEDIATE 'SELECT ?' USING 1"],
            expected_key: "syntax:stmt_execute_immediate",
        },
        EffectConstructTestCase {
            description: "ANALYZE TABLE FOR COLUMNS names its own key",
            setup: &[
                "CREATE TABLE t (a INT NOT NULL, b STRING)",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &["ANALYZE TABLE t COMPUTE STATISTICS FOR COLUMNS a"],
            expected_key: "syntax:stmt_analyze_table",
        },
        EffectConstructTestCase {
            description: "REPLACE WHERE names the INSERT INTO form that documents it, not the INSERT node",
            setup: &[
                "CREATE TABLE t (a INT NOT NULL, b STRING)",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO t REPLACE WHERE a > 1 SELECT * FROM u"],
            expected_key: "syntax:stmt_insert_into",
        },
        EffectConstructTestCase {
            description: "REPLACE USING inside a transaction the case opened names its own key",
            setup: &[
                "CREATE TABLE t (a INT NOT NULL, b STRING)",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &[
                "BEGIN TRANSACTION",
                "INSERT INTO t REPLACE USING (a) SELECT * FROM u",
            ],
            expected_key: "syntax:stmt_insert_replace_using",
        },
        EffectConstructTestCase {
            description: "a shallow clone of a shallow clone names the CLONE key",
            setup: &["CREATE TABLE t (a INT)", "CREATE TABLE s SHALLOW CLONE t"],
            statements: &["CREATE TABLE u SHALLOW CLONE s"],
            expected_key: "syntax:stmt_create_table_clone",
        },
        EffectConstructTestCase {
            description: "a SET of a setting that is no form of its own names the SET",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["SET SPARK.SQL.SHUFFLE.PARTITIONS = 10"],
            expected_key: "node:set_statement",
        },
        EffectConstructTestCase {
            description: "SET STATEMENT_TIMEOUT beyond what Databricks accepts names its own key, not the SET",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["SET STATEMENT_TIMEOUT = 999999"],
            expected_key: "syntax:stmt_set_statement_timeout",
        },
        EffectConstructTestCase {
            description: "CLEAR CACHE refused inside a transaction names its own key, not the utility statement",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["BEGIN TRANSACTION", "CLEAR CACHE"],
            expected_key: "syntax:stmt_clear_cache",
        },
        EffectConstructTestCase {
            description: "a refused materialized view without a refresh policy names CREATE MATERIALIZED VIEW",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["CREATE MATERIALIZED VIEW t AS SELECT a FROM t"],
            expected_key: "syntax:stmt_create_materialized_view",
        },
        EffectConstructTestCase {
            description: "a refused materialized view with a refresh policy names the refresh policy form",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["CREATE MATERIALIZED VIEW t REFRESH POLICY FULL AS SELECT a FROM t"],
            expected_key: "syntax:stmt_create_materialized_view_refresh_policy",
        },
        EffectConstructTestCase {
            description: "a temporary view USING a data source names its own key, not the utility statement",
            setup: &[],
            statements: &["CREATE TEMPORARY VIEW tv USING PARQUET OPTIONS (path '/tmp/p1')"],
            expected_key: "syntax:stmt_create_temporary_view_using",
        },
        EffectConstructTestCase {
            description: "a temporary view USING a data source with typed columns, replaced, names the same key",
            setup: &[],
            statements: &[
                "CREATE OR REPLACE TEMPORARY VIEW tv (a INT, b STRING) USING CSV OPTIONS (path '/tmp/d1')",
            ],
            expected_key: "syntax:stmt_create_temporary_view_using",
        },
        EffectConstructTestCase {
            description: "a global temporary view USING a data source names the same key",
            setup: &[],
            statements: &["CREATE GLOBAL TEMPORARY VIEW tv USING PARQUET OPTIONS (path '/tmp/p1')"],
            expected_key: "syntax:stmt_create_temporary_view_using",
        },
        EffectConstructTestCase {
            description: "CREATE DATABASE names its own key, not CREATE SCHEMA",
            setup: &[],
            statements: &["CREATE DATABASE default"],
            expected_key: "syntax:stmt_create_database",
        },
        EffectConstructTestCase {
            description: "ALTER TABLE ... RECOVER PARTITIONS inside a transaction names its own key",
            setup: &["CREATE TABLE p (a INT, b INT) PARTITIONED BY (b)"],
            statements: &["BEGIN TRANSACTION", "ALTER TABLE p RECOVER PARTITIONS"],
            expected_key: "syntax:stmt_alter_table_recover_partitions",
        },
        EffectConstructTestCase {
            description: "a refused foreign key written ENABLE NOVALIDATE names that form, not the plain constraint",
            setup: &["CREATE TABLE p (a INT NOT NULL)"],
            statements: &[
                "CREATE TABLE u (a INT, FOREIGN KEY (a) REFERENCES p (a) ENABLE NOVALIDATE)",
            ],
            expected_key: "syntax:stmt_table_constraint_novalidate",
        },
        EffectConstructTestCase {
            description: "a refused foreign key without ENABLE NOVALIDATE names the table constraint",
            setup: &["CREATE TABLE p (a INT NOT NULL)"],
            statements: &["CREATE TABLE u (a INT, FOREIGN KEY (a) REFERENCES p (a))"],
            expected_key: "syntax:stmt_table_constraint",
        },
        EffectConstructTestCase {
            description: "a refused ALTER TABLE ADD FOREIGN KEY ... ENABLE NOVALIDATE names that form",
            setup: &["CREATE TABLE p (a INT NOT NULL)", "CREATE TABLE u (a INT)"],
            statements: &["ALTER TABLE u ADD FOREIGN KEY (a) REFERENCES p (a) ENABLE NOVALIDATE"],
            expected_key: "syntax:stmt_alter_table_add_constraint_novalidate",
        },
        EffectConstructTestCase {
            description: "a column's own refused REFERENCES names the column constraint, not the column",
            setup: &["CREATE TABLE p (a INT NOT NULL)"],
            statements: &["CREATE TABLE u (a INT REFERENCES p (a))"],
            expected_key: "syntax:stmt_column_constraint",
        },
        EffectConstructTestCase {
            description: "a column's own unnamed PRIMARY KEY names the column constraint, not the column",
            setup: &[],
            statements: &["CREATE TABLE u (a INT NOT NULL PRIMARY KEY, b STRING)"],
            expected_key: "syntax:stmt_column_constraint",
        },
        EffectConstructTestCase {
            description: "a refused table stored as a Hive format names the Hive-format form",
            setup: &[],
            statements: &["CREATE TABLE IF NOT EXISTS u (a INT) STORED AS PARQUET"],
            expected_key: "syntax:stmt_create_table_hive_format",
        },
        EffectConstructTestCase {
            description: "an INSERT into a partition spec without a value names the partition spec, not the INSERT",
            setup: &["CREATE TABLE p (a INT, b INT) PARTITIONED BY (b)"],
            statements: &["INSERT INTO p PARTITION (b) VALUES (7, 3)"],
            expected_key: "syntax:stmt_partition_spec",
        },
        EffectConstructTestCase {
            description: "ANALYZE TABLE of a table the case did not create names its own key, not the table",
            setup: &[],
            statements: &["ANALYZE TABLE t COMPUTE STATISTICS"],
            expected_key: "syntax:stmt_analyze_table",
        },
        EffectConstructTestCase {
            description: "REFRESH TABLE of a table the case did not create names its own key, not the table",
            setup: &[],
            statements: &["REFRESH TABLE t"],
            expected_key: "syntax:stmt_refresh_table",
        },
        EffectConstructTestCase {
            description: "a refused CREATE OR REPLACE FUNCTION AS a class names the class form",
            setup: &[],
            statements: &["CREATE OR REPLACE FUNCTION f1 AS 'org.example.udf.Abs'"],
            expected_key: "syntax:stmt_create_function_class",
        },
        EffectConstructTestCase {
            description: "REFRESH FUNCTION of a function the case did not create names its own key",
            setup: &[],
            statements: &["REFRESH FUNCTION f"],
            expected_key: "syntax:stmt_refresh_function",
        },
        EffectConstructTestCase {
            description: "a time read after SET TIME ZONE names that SET, not the statement reading",
            setup: &["CREATE TABLE log (z STRING)"],
            statements: &[
                "SET TIME ZONE 'America/Havana'",
                "INSERT INTO log SELECT CAST(TIMESTAMP '2026-01-01 00:00:00' AS STRING) AS z",
            ],
            expected_key: "syntax:stmt_set_time_zone",
        },
        EffectConstructTestCase {
            description: "a time read after SET TIMEZONE = names that spelling's key",
            setup: &["CREATE TABLE log (z STRING)"],
            statements: &[
                "SET TIMEZONE = America/Havana",
                "INSERT INTO log SELECT CAST(TIMESTAMP '2026-01-01 00:00:00' AS STRING) AS z",
            ],
            expected_key: "syntax:stmt_set_timezone",
        },
    ];
    let links: String = std::fs::read_to_string(FORM_LINKS).expect("Databricks form links read");
    for test_case in test_cases {
        let setup: Vec<String> = test_case
            .setup
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let statements: Vec<String> = test_case
            .statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let refusal = analyze_effect((&setup, &statements), &[], false).err();
        let key = refusal
            .as_ref()
            .and_then(|refusal| refusal.construct.as_ref())
            .map(|construct| construct.key());
        assert_eq!(
            key.as_deref(),
            Some(test_case.expected_key),
            "{}: {:?}",
            test_case.description,
            refusal.map(|refusal| refusal.reason)
        );
        assert!(
            !test_case.expected_key.starts_with("syntax:")
                || accounts_once(&links, test_case.expected_key),
            "{}: {} needs either a form link of its own or a no_form entry, so its refusal names a form or says why none",
            test_case.description,
            test_case.expected_key
        );
    }
}
