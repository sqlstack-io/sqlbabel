//! Databricks column masks, SET MASK and DROP MASK: later reads of a masked table return the mask function's value, and statements whose effect on a mask no recording shows are refused.

use crate::databricks::analysis::main::analyze_effect::analyze_effect;
use crate::databricks::conversion::models::EffectProbe;
use crate::databricks::conversion::tests::test_types::{EffectTestCase, ProbeTestCase};

#[test]
fn given_column_masks_when_converted_then_reads_return_the_mask_or_are_refused() {
    let test_cases = [
        EffectTestCase {
            description: "a read of a column with a mask reads the mask function's value, as Databricks returns it",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &[
                "ALTER TABLE t ALTER COLUMN b SET MASK f1",
                "INSERT INTO log SELECT a, b FROM t",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "INSERT INTO \"log\" SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM (SELECT \"a\" AS \"a\", (CAST('***' AS VARCHAR)) AS \"b\" FROM \"t\") AS \"t\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DROP MASK after SET MASK reads the column's own values again",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &[
                "ALTER TABLE t ALTER COLUMN b SET MASK f1",
                "ALTER TABLE t ALTER COLUMN b DROP MASK",
                "INSERT INTO log SELECT a, b FROM t",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "CHECKPOINT",
                "INSERT INTO \"log\" SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"t\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a masked table read under its alias in a join reads the mask under that alias",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &[
                "ALTER TABLE t ALTER COLUMN b SET MASK f1",
                "INSERT INTO log SELECT x.a, y.b FROM t AS x JOIN t AS y ON x.a = y.a",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "INSERT INTO \"log\" SELECT \"x\".\"a\" AS \"a\", \"y\".\"b\" AS \"b\" FROM (SELECT \"a\" AS \"a\", (CAST('***' AS VARCHAR)) AS \"b\" FROM \"t\") AS \"x\" INNER JOIN (SELECT \"a\" AS \"a\", (CAST('***' AS VARCHAR)) AS \"b\" FROM \"t\") AS \"y\" ON (\"x\".\"a\" = \"y\".\"a\")",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a mask given USING COLUMNS is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &["ALTER TABLE t ALTER COLUMN b SET MASK f1 USING COLUMNS (a)"],
            expected_statements: &[],
            expected_refusal: "USING COLUMNS",
        },
        EffectTestCase {
            description: "a mask whose function returns another type than the column is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &[
                "CREATE FUNCTION f2(b STRING) RETURNS INT RETURN 1",
                "ALTER TABLE t ALTER COLUMN b SET MASK f2",
            ],
            expected_statements: &[],
            expected_refusal: "only a SQL function the case created, not temporary, of one parameter and a result of the column's type",
        },
        EffectTestCase {
            description: "a view reading a masked table is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &[
                "ALTER TABLE t ALTER COLUMN b SET MASK f1",
                "CREATE VIEW w AS SELECT a, b FROM t",
            ],
            expected_statements: &[],
            expected_refusal: "applies a column mask to the rows this statement reads",
        },
        EffectTestCase {
            description: "dropping the function of a mask is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &[
                "ALTER TABLE t ALTER COLUMN b SET MASK f1",
                "DROP FUNCTION f1",
            ],
            expected_statements: &[],
            expected_refusal: "masks a column, and no recording shows what Databricks does to the mask",
        },
        EffectTestCase {
            description: "dropping a masked column is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING) TBLPROPERTIES ('delta.columnMapping.mode' = 'name')",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &[
                "ALTER TABLE t ALTER COLUMN b SET MASK f1",
                "ALTER TABLE t DROP COLUMN b",
            ],
            expected_statements: &[],
            expected_refusal: "is masked, and no recording shows what Databricks does to its mask",
        },
        EffectTestCase {
            description: "renaming a masked column is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING) TBLPROPERTIES ('delta.columnMapping.mode' = 'name')",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &[
                "ALTER TABLE t ALTER COLUMN b SET MASK f1",
                "ALTER TABLE t RENAME COLUMN b TO c",
            ],
            expected_statements: &[],
            expected_refusal: "is masked, and no recording shows what Databricks does to its mask",
        },
        EffectTestCase {
            description: "an UPDATE of a masked table is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &[
                "ALTER TABLE t ALTER COLUMN b SET MASK f1",
                "UPDATE t SET a = 2",
            ],
            expected_statements: &[],
            expected_refusal: "applies a column mask to the rows this statement reads",
        },
        EffectTestCase {
            description: "a CTE named as a masked table is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &[
                "ALTER TABLE t ALTER COLUMN b SET MASK f1",
                "INSERT INTO log WITH t AS (SELECT 1 AS a, 'z' AS b) SELECT a, b FROM t",
            ],
            expected_statements: &[],
            expected_refusal: "no rule converts a common table named as a masked table",
        },
        EffectTestCase {
            description: "replacing a masked table is refused, as no recording shows whether its mask stays",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &[
                "ALTER TABLE t ALTER COLUMN b SET MASK f1",
                "CREATE OR REPLACE TABLE t (a INT, b STRING)",
            ],
            expected_statements: &[],
            expected_refusal: "whether Databricks keeps it when the table is replaced",
        },
        EffectTestCase {
            description: "renaming a masked table is refused, as no recording shows whether its mask moves with it",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &[
                "ALTER TABLE t ALTER COLUMN b SET MASK f1",
                "ALTER TABLE t RENAME TO t2",
            ],
            expected_statements: &[],
            expected_refusal: "whether Databricks keeps it when the table is renamed",
        },
        EffectTestCase {
            description: "a table dropped and created again under a masked table's name reads unmasked",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &[
                "ALTER TABLE t ALTER COLUMN b SET MASK f1",
                "DROP TABLE t",
                "CREATE TABLE t (a INT, b STRING)",
                "INSERT INTO log SELECT a, b FROM t",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "DROP TABLE \"t\"",
                "CREATE TABLE \"t\" (\"a\" INTEGER, \"b\" VARCHAR)",
                "INSERT INTO \"log\" SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"t\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a table created LIKE a masked table is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &[
                "ALTER TABLE t ALTER COLUMN b SET MASK f1",
                "CREATE TABLE u LIKE t",
            ],
            expected_statements: &[],
            expected_refusal: "masks and layout LIKE copies",
        },
        EffectTestCase {
            description: "a clone of a masked table is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &[
                "ALTER TABLE t ALTER COLUMN b SET MASK f1",
                "CREATE TABLE u DEEP CLONE t",
            ],
            expected_statements: &[],
            expected_refusal: "masks and layout CLONE copies",
        },
        EffectTestCase {
            description: "a read of a materialized view's column after SET MASK reads the mask function's value",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
                "CREATE MATERIALIZED VIEW mv AS SELECT a, b FROM t",
            ],
            statements: &[
                "ALTER MATERIALIZED VIEW mv ALTER COLUMN b SET MASK f1",
                "INSERT INTO log SELECT a, b FROM mv",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "INSERT INTO \"log\" SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM (SELECT \"a\" AS \"a\", (CAST('***' AS VARCHAR)) AS \"b\" FROM \"mv\") AS \"mv\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a comment on a materialized view's column comments the column of the table DuckDB holds it as",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a, b FROM t",
            ],
            statements: &[
                "ALTER MATERIALIZED VIEW mv ALTER COLUMN b COMMENT 'it\\'s c'",
                "INSERT INTO log SELECT a, b FROM mv",
            ],
            expected_statements: &[
                "COMMENT ON COLUMN \"mv\".\"b\" IS 'it''s c'",
                "INSERT INTO \"log\" SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"mv\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a mask on a materialized view another one reads is refused, as no recording shows whether its refresh reads the mask",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
                "CREATE MATERIALIZED VIEW mv AS SELECT a, b FROM t",
                "CREATE MATERIALIZED VIEW mv2 AS SELECT b FROM mv",
            ],
            statements: &["ALTER MATERIALIZED VIEW mv ALTER COLUMN b SET MASK f1"],
            expected_statements: &[],
            expected_refusal: "another materialized view reads `mv`",
        },
        EffectTestCase {
            description: "REFRESH of a materialized view with a mask is refused, as no recording shows whether the mask survives it",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
                "CREATE MATERIALIZED VIEW mv AS SELECT a, b FROM t",
            ],
            statements: &[
                "ALTER MATERIALIZED VIEW mv ALTER COLUMN b SET MASK f1",
                "REFRESH MATERIALIZED VIEW mv",
            ],
            expected_statements: &[],
            expected_refusal: "applies a column mask",
        },
        EffectTestCase {
            description: "a mask on a materialized view's column by a function of another type is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE FUNCTION f2(a INT) RETURNS INT RETURN 0",
                "CREATE MATERIALIZED VIEW mv AS SELECT a, b FROM t",
            ],
            statements: &["ALTER MATERIALIZED VIEW mv ALTER COLUMN b SET MASK f2"],
            expected_statements: &[],
            expected_refusal: "no rule masks a STRING column with `f2`",
        },
        EffectTestCase {
            description: "a streaming table's column takes a mask, which later reads apply, and a comment",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
            ],
            statements: &[
                "CREATE STREAMING TABLE st AS SELECT a, b FROM STREAM(t)",
                "ALTER STREAMING TABLE st ALTER COLUMN a COMMENT 'c'",
                "ALTER STREAMING TABLE st ALTER COLUMN b SET MASK f1",
                "INSERT INTO log SELECT a, b FROM st",
            ],
            expected_statements: &[
                "CREATE TABLE \"st\" AS SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"t\"",
                "COMMENT ON COLUMN \"st\".\"a\" IS 'c'",
                "CHECKPOINT",
                "INSERT INTO \"log\" SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM (SELECT \"a\" AS \"a\", (CAST('***' AS VARCHAR)) AS \"b\" FROM \"st\") AS \"st\"",
            ],
            expected_refusal: "",
        },
    ];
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
        let converted = analyze_effect((&setup, &statements), &[], false);
        let reason = converted
            .as_ref()
            .map_or_else(|refusal| refusal.reason.clone(), |_| String::new());
        assert_eq!(
            (
                converted.map_or_else(|_| Vec::new(), |converted| converted.statements),
                reason.contains(test_case.expected_refusal),
                reason.is_empty(),
            ),
            (
                test_case
                    .expected_statements
                    .iter()
                    .map(|sql| (*sql).to_owned())
                    .collect::<Vec<String>>(),
                true,
                test_case.expected_refusal.is_empty(),
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_a_probe_of_a_masked_table_when_converted_then_it_is_refused() {
    let test_cases = [
        ProbeTestCase {
            description: "a probe of a masked table is refused, as no recording shows what Databricks returns to it",
            catalogue: None,
            table: Some("t"),
            names: &[],
            statements: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
                "ALTER TABLE t ALTER COLUMN b SET MASK f1",
            ],
            expected_setup: "",
            expected_probe: "",
        },
        ProbeTestCase {
            description: "a probe of a table whose mask was dropped reads its rows",
            catalogue: None,
            table: Some("t"),
            names: &[],
            statements: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'",
                "ALTER TABLE t ALTER COLUMN b SET MASK f1",
                "ALTER TABLE t ALTER COLUMN b DROP MASK",
            ],
            expected_setup: "",
            expected_probe: "SELECT * FROM \"t\" ORDER BY ALL",
        },
    ];
    for test_case in test_cases {
        let probe = EffectProbe {
            catalogue: test_case.catalogue.map(str::to_owned),
            table: test_case.table.map(str::to_owned),
            names: test_case
                .names
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
        };
        let statements: Vec<String> = test_case
            .statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let converted: (String, String) = analyze_effect((&[], &statements), &[probe], false)
            .map(|converted| (converted.setup.concat(), converted.probes.concat()))
            .unwrap_or_default();
        assert_eq!(
            converted,
            (
                test_case.expected_setup.to_owned(),
                test_case.expected_probe.to_owned()
            ),
            "{}",
            test_case.description
        );
    }
}
