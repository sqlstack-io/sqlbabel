//! BigQuery effect statements and probes converted to DuckDB, and the ones refused because BigQuery rejects them, stores them otherwise, or its probe cannot read them.

use crate::bigquery::analysis::main::analyze_effect::analyze_effect;
use crate::bigquery::conversion::models::EffectProbe;
use crate::bigquery::conversion::tests::test_types::EffectTestCase;

#[test]
fn given_effect_statements_when_converted_then_duckdb_runs_them_alike_or_they_are_refused() {
    let test_cases = [
        EffectTestCase {
            description: "INT64 and NULL values are stored bare, as the column's type governs; an INT64 into a FLOAT64 column is widened",
            setup: &["CREATE TABLE t (a INT64, b STRING, c FLOAT64)"],
            statements: &["INSERT INTO t (a, b, c) VALUES (1, NULL, 2)"],
            probes: &[],
            expected: &[
                "INSERT INTO \"t\" (\"a\", \"b\", \"c\") VALUES (1, NULL, CAST(2.0 AS DOUBLE))",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "an INSERT naming no columns writes every column in order",
            setup: &[
                "CREATE TABLE t (a INT64, b STRING)",
                "CREATE TABLE u (x INT64, y STRING)",
            ],
            statements: &["INSERT INTO t SELECT x, y FROM u"],
            probes: &[],
            expected: &[
                "INSERT INTO \"t\" (\"a\", \"b\") SELECT \"x\" AS \"x\", \"y\" AS \"y\" FROM \"u\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "UPDATE ... FROM is a MERGE, which raises as BigQuery does where a target row matches several source rows",
            setup: &[
                "CREATE TABLE t (a INT64, b STRING)",
                "CREATE TABLE u (a INT64, c STRING)",
            ],
            statements: &["UPDATE t SET b = u.c FROM u WHERE t.a = u.a"],
            probes: &[],
            expected: &[
                "MERGE INTO \"t\" AS \"t\" USING \"u\" AS \"u\" ON ((\"t\".\"a\" = \"u\".\"a\")) AND (SELECT CASE WHEN EXISTS (SELECT 1 FROM \"t\" AS \"t\" JOIN \"u\" AS \"u\" ON ((\"t\".\"a\" = \"u\".\"a\")) GROUP BY \"t\".rowid HAVING count(*) > 1) THEN CAST(error('MERGE INTO command cannot affect the same target row more than once') AS BOOLEAN) ELSE true END) WHEN MATCHED THEN UPDATE SET \"b\" = \"u\".\"c\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a MERGE into a table with a column named rowid, which hides the row identity the check for a second match reads",
            setup: &[
                "CREATE TABLE t (rowid INT64, a INT64, b STRING)",
                "CREATE TABLE u (a INT64, c STRING)",
            ],
            statements: &["MERGE t USING u ON t.a = u.a WHEN MATCHED THEN UPDATE SET b = u.c"],
            probes: &[],
            expected: &[],
            expected_refusal: "a MERGE target with a column named rowid",
        },
        EffectTestCase {
            description: "INSERT ROW takes the source's columns by position, whatever their names",
            setup: &[
                "CREATE TABLE t (a INT64, b STRING)",
                "CREATE TABLE u (y INT64, x STRING)",
            ],
            statements: &["MERGE t USING u AS s ON t.a = s.y WHEN NOT MATCHED THEN INSERT ROW"],
            probes: &[],
            expected: &[
                "MERGE INTO \"t\" AS \"t\" USING \"u\" AS \"s\" ON (\"t\".\"a\" = \"s\".\"y\") WHEN NOT MATCHED THEN INSERT (\"a\", \"b\") VALUES (\"s\".\"y\", \"s\".\"x\")",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a description set on a column is a DuckDB comment",
            setup: &["CREATE TABLE t (a INT64)"],
            statements: &["ALTER TABLE t ALTER COLUMN a SET OPTIONS (description = \"it's\")"],
            probes: &[],
            expected: &["COMMENT ON COLUMN \"t\".\"a\" IS 'it''s'"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a table without FLOAT64 columns is probed by every value, NULLs last whatever the session's order",
            setup: &["CREATE TABLE t (a INT64, b STRING)"],
            statements: &[],
            probes: &["t"],
            expected: &["SELECT * FROM \"t\" ORDER BY COLUMNS(*) ASC NULLS LAST"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a table with FLOAT64 columns is probed by every value, NULLs last, then by the row's text, which orders values DuckDB holds equal",
            setup: &[
                "CREATE SCHEMA s2",
                "CREATE TABLE s2.f (x FLOAT64, k INT64, y FLOAT64)",
            ],
            statements: &[],
            probes: &["s2.f"],
            expected: &[
                "SELECT * FROM \"s2\".\"f\" ORDER BY COLUMNS(*) ASC NULLS LAST, CAST(\"f\" AS VARCHAR)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a table with an ARRAY column is refused, as BigQuery's probe cannot order it",
            setup: &["CREATE TABLE g AS SELECT 1 AS k, [1, 2] AS arr"],
            statements: &[],
            probes: &["g"],
            expected: &[],
            expected_refusal: "the probe cannot order `g` as DuckDB does: `arr` is ARRAY<INT64>",
        },
        EffectTestCase {
            description: "a table function whose body names a column as its parameter is refused, as BigQuery reads the column and the macro would read the parameter",
            setup: &[],
            statements: &[
                "CREATE TABLE FUNCTION f(p INT64) AS (SELECT p AS r FROM UNNEST([42]) AS p)",
            ],
            probes: &[],
            expected: &[],
            expected_refusal: "the body names something `p` other than by reading it",
        },
        EffectTestCase {
            description: "a table function whose parameter is named as another table function's column is refused, as BigQuery reads that column",
            setup: &["CREATE TABLE FUNCTION f(x INT64) AS (SELECT x + 41 AS p)"],
            statements: &["CREATE TABLE FUNCTION g(p INT64) AS (SELECT p AS r FROM f(1))"],
            probes: &[],
            expected: &[],
            expected_refusal: "a column a table function or the body may return without naming it",
        },
        EffectTestCase {
            description: "a table function whose body reads its parameter beside other names converts",
            setup: &[],
            statements: &[
                "CREATE TABLE FUNCTION f(p INT64) AS (SELECT p + v AS r FROM UNNEST([42]) AS v)",
            ],
            probes: &[],
            expected: &[
                "CREATE MACRO \"main\".\"f\"(\"p\") AS TABLE SELECT (\"p\" + \"v\") AS \"r\" FROM (SELECT unnest(CAST([42] AS BIGINT[])) AS \"v\")",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "statements ending inside a transaction are refused, as what they commit is unknown",
            setup: &["CREATE TABLE t (a INT64)"],
            statements: &["BEGIN", "INSERT INTO t (a) VALUES (1)"],
            probes: &[],
            expected: &[],
            expected_refusal: "end inside an open transaction",
        },
        EffectTestCase {
            description: "DDL inside a transaction is refused",
            setup: &["CREATE TABLE t (a INT64)"],
            statements: &["BEGIN", "DROP TABLE t", "COMMIT"],
            probes: &[],
            expected: &[],
            expected_refusal: "no rule converts a drop_table statement inside a transaction",
        },
        EffectTestCase {
            description: "an UPDATE without WHERE is refused, as BigQuery rejects it",
            setup: &["CREATE TABLE t (a INT64)"],
            statements: &["UPDATE t SET a = 1"],
            probes: &[],
            expected: &[],
            expected_refusal: "BigQuery requires a WHERE clause on update",
        },
        EffectTestCase {
            description: "NUMERIC widened to FLOAT64 is refused, as DuckDB may round it otherwise",
            setup: &["CREATE TABLE t (a NUMERIC)"],
            statements: &["ALTER TABLE t ALTER COLUMN a SET DATA TYPE FLOAT64"],
            probes: &[],
            expected: &[],
            expected_refusal: "no rule widens NUMERIC to FLOAT64",
        },
        EffectTestCase {
            description: "a column a view reads is not dropped, as the view's SQL was converted for it",
            setup: &[
                "CREATE TABLE t (a INT64, b STRING)",
                "CREATE VIEW v AS SELECT a FROM t",
            ],
            statements: &["ALTER TABLE t DROP COLUMN b"],
            probes: &[],
            expected: &[],
            expected_refusal: "the view `v` reads `t`",
        },
        EffectTestCase {
            description: "two table names differing only in case are two tables in BigQuery and one in DuckDB",
            setup: &["CREATE TABLE t (a INT64)"],
            statements: &["INSERT INTO T (a) VALUES (1)"],
            probes: &[],
            expected: &[],
            expected_refusal: "`t` and `T` are two tables in BigQuery and one in DuckDB",
        },
        EffectTestCase {
            description: "a column added with a default is refused, as DuckDB writes the default into the rows a table holds",
            setup: &["CREATE TABLE t (a INT64)"],
            statements: &["ALTER TABLE t ADD COLUMN b STRING DEFAULT 'd'"],
            probes: &[],
            expected: &[],
            expected_refusal: "no rule adds a column with a default",
        },
    ];

    for test_case in test_cases {
        let owned = |texts: &[&str]| -> Vec<String> {
            texts.iter().map(|text| (*text).to_owned()).collect()
        };
        let probes: Vec<EffectProbe> = test_case
            .probes
            .iter()
            .map(|table| EffectProbe {
                table: Some((*table).to_owned()),
                ..EffectProbe::default()
            })
            .collect();
        let converted = analyze_effect(
            (&owned(test_case.setup), &owned(test_case.statements)),
            &probes,
        );
        let written: Vec<String> = converted.as_ref().map_or_else(
            |_| Vec::new(),
            |converted| {
                converted
                    .statements
                    .iter()
                    .chain(&converted.probes)
                    .cloned()
                    .collect()
            },
        );
        let reason: String = converted
            .as_ref()
            .map_or_else(|refusal| refusal.reason.clone(), |_| String::new());
        assert_eq!(
            (
                written,
                reason.contains(test_case.expected_refusal),
                reason.is_empty()
            ),
            (
                owned(test_case.expected),
                true,
                test_case.expected_refusal.is_empty()
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}
