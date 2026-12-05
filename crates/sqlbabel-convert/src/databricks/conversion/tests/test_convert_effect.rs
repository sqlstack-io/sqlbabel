//! Databricks effect statements converted to DuckDB, and the ones refused because Databricks rejects or stores them otherwise.

use crate::databricks::analysis::main::analyze_effect::analyze_effect;
use crate::databricks::conversion::models::EffectProbe;
use crate::databricks::conversion::tests::test_types::{
    EffectConstructTestCase, EffectTestCase, ProbeTestCase, ZoneTestCase,
};

/// What the refusal of a statement that depends on the session zone, after the script sets a zone other than UTC, says.
const SCRIPT_ZONE: &str = "after the script sets the session time zone to";
/// The Databricks form links, where each key a whole-statement refusal names needs a link of its own.
const FORM_LINKS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../coverage/translation-databricks/form-links.toml"
);

#[test]
fn given_effect_statements_when_converted_then_duckdb_runs_them_alike_or_they_are_refused() {
    let test_cases = [
        EffectTestCase {
            description: "a NULL is stored as its column's type",
            setup: &["CREATE TABLE t (a INT NOT NULL, b STRING) USING DELTA"],
            statements: &["INSERT INTO t VALUES (1, 'x'), (2, NULL)"],
            expected_statements: &["INSERT INTO \"t\" VALUES (1, 'x'), (2, CAST(NULL AS VARCHAR))"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "an INSERT VALUES cell adding a NULL to a cast that rejects its text is refused, as Databricks evaluates the cast",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["INSERT INTO t VALUES (CAST('x' AS INT) + CAST(NULL AS INT))"],
            expected_statements: &[],
            expected_refusal: "a NULL literal beside an operand that can raise",
        },
        EffectTestCase {
            description: "a NULL beside an overflowing sum on rows of a stored table, which Databricks folds to NULL as DuckDB does",
            setup: &[
                "CREATE TABLE t (x1 INT, s STRING)",
                "CREATE TABLE log (r INT)",
            ],
            statements: &["INSERT INTO log SELECT (x1 + 1) + CAST(NULL AS INT) AS r FROM t"],
            expected_statements: &[
                "INSERT INTO \"log\" SELECT (((\"x1\" + 1)) + CAST(NULL AS INTEGER)) AS \"r\" FROM \"t\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a NULL beside a cast that rejects its text on rows of a view, whose column may read an expression, is refused",
            setup: &[
                "CREATE TABLE t (x1 INT, s STRING)",
                "CREATE VIEW w AS SELECT CAST(s AS INT) AS v FROM t",
                "CREATE TABLE log (r INT)",
            ],
            statements: &["INSERT INTO log SELECT v + CAST(NULL AS INT) AS r FROM w"],
            expected_statements: &[],
            expected_refusal: "a NULL literal beside an operand that can raise",
        },
        EffectTestCase {
            description: "an INT literal at INT's maximum is stored in an INT column, its own type",
            setup: &["CREATE TABLE t (a INT, b SMALLINT)"],
            statements: &["INSERT INTO t VALUES (2147483647, 7)"],
            expected_statements: &["INSERT INTO \"t\" VALUES (2147483647, CAST(7 AS SMALLINT))"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a BIGINT literal just beyond INT's maximum is refused in an INT column",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["INSERT INTO t VALUES (2147483648)"],
            expected_statements: &[],
            expected_refusal: "no rule stores a BIGINT in a INT column",
        },
        EffectTestCase {
            description: "an integer literal is stored in a wider integer and in a decimal it fits",
            setup: &["CREATE TABLE t (a BIGINT, b DECIMAL(5,2))"],
            statements: &["INSERT INTO t VALUES (7, 3)"],
            expected_statements: &[
                "INSERT INTO \"t\" VALUES (CAST(7 AS BIGINT), CAST(3 AS DECIMAL(5, 2)))",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "an integer literal too wide for the decimal's whole digits is refused",
            setup: &["CREATE TABLE t (b DECIMAL(3,2))"],
            statements: &["INSERT INTO t VALUES (12)"],
            expected_statements: &[],
            expected_refusal: "no rule stores a INT in a DECIMAL(3,2) column",
        },
        EffectTestCase {
            description: "a fraction stored in an integer column is refused, as Databricks casts it by its own rules",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["INSERT INTO t VALUES (1.5)"],
            expected_statements: &[],
            expected_refusal: "no rule stores a DECIMAL(2,1) in a INT column",
        },
        EffectTestCase {
            description: "DEFAULT converts on a table whose columns may have defaults",
            setup: &[
                "CREATE TABLE t (a INT, b STRING) TBLPROPERTIES ('delta.feature.allowColumnDefaults' = 'supported')",
            ],
            statements: &[
                "ALTER TABLE t ALTER COLUMN b SET DEFAULT 'd'",
                "INSERT INTO t VALUES (1, DEFAULT)",
                "UPDATE t SET b = DEFAULT WHERE a = 1",
            ],
            expected_statements: &[
                "ALTER TABLE \"t\" ALTER COLUMN \"b\" SET DEFAULT 'd'",
                "INSERT INTO \"t\" VALUES (1, DEFAULT)",
                "UPDATE \"t\" SET \"b\" = DEFAULT WHERE (\"a\" = 1)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DEFAULT in VALUES on a table without column defaults stores NULL, as Databricks's recording shows",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["INSERT INTO t VALUES (4, DEFAULT)"],
            expected_statements: &["INSERT INTO \"t\" VALUES (4, DEFAULT)"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a column default without the defaults feature is refused, as Databricks rejects it",
            setup: &["CREATE TABLE t (a INT, b STRING DEFAULT 'd')"],
            statements: &["INSERT INTO t (a) VALUES (1)"],
            expected_statements: &[],
            expected_refusal: "allowColumnDefaults",
        },
        EffectTestCase {
            description: "INSERT OVERWRITE deletes every row, then inserts",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["INSERT OVERWRITE t SELECT a + 1 AS a, b FROM t"],
            expected_statements: &[
                "DELETE FROM \"t\"; INSERT INTO \"t\" SELECT (\"a\" + 1) AS \"a\", \"b\" AS \"b\" FROM \"t\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "each MERGE clause reads what Databricks lets it read, the target under its alias",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE s (a INT, b STRING)",
            ],
            statements: &[
                "MERGE INTO t AS g USING s ON g.a = s.a WHEN MATCHED AND s.b IS NULL THEN DELETE \
                 WHEN MATCHED THEN UPDATE SET b = s.b WHEN NOT MATCHED THEN INSERT (a, b) VALUES (s.a, s.b) \
                 WHEN NOT MATCHED BY SOURCE THEN DELETE",
            ],
            expected_statements: &[
                "MERGE INTO \"t\" AS \"g\" USING \"s\" ON (\"g\".\"a\" = \"s\".\"a\") \
                 WHEN MATCHED AND (\"s\".\"b\" IS NULL) THEN DELETE \
                 WHEN MATCHED THEN UPDATE SET \"b\" = \"s\".\"b\" \
                 WHEN NOT MATCHED THEN INSERT (\"a\", \"b\") VALUES (\"s\".\"a\", \"s\".\"b\") \
                 WHEN NOT MATCHED BY SOURCE THEN DELETE",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a not-matched insert reading the target is refused, as the target has no row there",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE s (a INT, b STRING)",
            ],
            statements: &[
                "MERGE INTO t USING s ON t.a = s.a WHEN NOT MATCHED THEN INSERT (a, b) VALUES (s.a, t.b)",
            ],
            expected_statements: &[],
            expected_refusal: "`t.b` names no column",
        },
        EffectTestCase {
            description: "columns are renamed and dropped on a table with column mapping, and the table renamed",
            setup: &[
                "CREATE TABLE t (a INT, b STRING) TBLPROPERTIES ('delta.columnMapping.mode' = 'name')",
            ],
            statements: &[
                "ALTER TABLE t ADD COLUMN c INT",
                "ALTER TABLE t RENAME COLUMN b TO z",
                "ALTER TABLE t DROP COLUMN c",
                "ALTER TABLE t RENAME TO u",
            ],
            expected_statements: &[
                "ALTER TABLE \"t\" ADD COLUMN \"c\" INTEGER",
                "ALTER TABLE \"t\" RENAME COLUMN \"b\" TO \"z\"",
                "ALTER TABLE \"t\" DROP COLUMN \"c\"",
                "ALTER TABLE \"t\" RENAME TO \"u\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a parenthesized drop of a missing column with IF EXISTS changes nothing; CHANGE COLUMN comments as ALTER COLUMN does, a backslash-escaped quote kept",
            setup: &[
                "CREATE TABLE t (a INT, b STRING) TBLPROPERTIES ('delta.columnMapping.mode' = 'name')",
            ],
            statements: &[
                "ALTER TABLE t DROP COLUMNS IF EXISTS (z)",
                "ALTER TABLE t CHANGE COLUMN b COMMENT 'a\\'b'",
            ],
            expected_statements: &["CHECKPOINT", "COMMENT ON COLUMN \"t\".\"b\" IS 'a''b'"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a named primary key on NOT NULL columns is information only, dropped and added again by name",
            setup: &["CREATE TABLE t (a INT NOT NULL, b STRING, CONSTRAINT k PRIMARY KEY (a))"],
            statements: &[
                "ALTER TABLE t DROP CONSTRAINT k",
                "ALTER TABLE t DROP CONSTRAINT IF EXISTS k",
                "ALTER TABLE t ADD CONSTRAINT j PRIMARY KEY (a)",
            ],
            expected_statements: &["CHECKPOINT", "CHECKPOINT", "CHECKPOINT"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a clustering column the table lacks is refused, as Databricks rejects it",
            setup: &[],
            statements: &["CREATE TABLE t (a INT, b INT) CLUSTER BY (zzz)"],
            expected_statements: &[],
            expected_refusal: "`zzz` is no column of the table",
        },
        EffectTestCase {
            description: "a table both partitioned and clustered is refused, as Databricks rejects it",
            setup: &[],
            statements: &["CREATE TABLE t (a INT, b INT) PARTITIONED BY (b) CLUSTER BY (a)"],
            expected_statements: &[],
            expected_refusal: "both partitioned and clustered",
        },
        EffectTestCase {
            description: "dropping a partition column is refused, also after it is renamed",
            setup: &[
                "CREATE TABLE t (a INT, b INT) PARTITIONED BY (b) TBLPROPERTIES ('delta.columnMapping.mode' = 'name')",
            ],
            statements: &[
                "ALTER TABLE t RENAME COLUMN b TO c",
                "ALTER TABLE t DROP COLUMN c",
            ],
            expected_statements: &[],
            expected_refusal: "partitions, clusters or keys the table",
        },
        EffectTestCase {
            description: "dropping a clustering column is refused",
            setup: &[
                "CREATE TABLE t (a INT, b INT) CLUSTER BY (a) TBLPROPERTIES ('delta.columnMapping.mode' = 'name')",
            ],
            statements: &["ALTER TABLE t DROP COLUMN a"],
            expected_statements: &[],
            expected_refusal: "partitions, clusters or keys the table",
        },
        EffectTestCase {
            description: "dropping NOT NULL or the column of a primary key is refused",
            setup: &[
                "CREATE TABLE t (a INT NOT NULL, b INT, CONSTRAINT k PRIMARY KEY (a)) TBLPROPERTIES ('delta.columnMapping.mode' = 'name')",
            ],
            statements: &["ALTER TABLE t ALTER COLUMN a DROP NOT NULL"],
            expected_statements: &[],
            expected_refusal: "is a primary key column",
        },
        EffectTestCase {
            description: "a primary key column is dropped once its constraint is",
            setup: &[
                "CREATE TABLE t (a INT NOT NULL, b INT, CONSTRAINT k PRIMARY KEY (a)) TBLPROPERTIES ('delta.columnMapping.mode' = 'name')",
            ],
            statements: &[
                "ALTER TABLE t DROP CONSTRAINT k",
                "ALTER TABLE t DROP COLUMN a",
            ],
            expected_statements: &["CHECKPOINT", "ALTER TABLE \"t\" DROP COLUMN \"a\""],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a primary key on a nullable column is refused, as Databricks rejects it",
            setup: &["CREATE TABLE t (a INT, CONSTRAINT k PRIMARY KEY (a))"],
            statements: &["INSERT INTO t VALUES (1)"],
            expected_statements: &[],
            expected_refusal: "`a` is no NOT NULL column",
        },
        EffectTestCase {
            description: "a second primary key is refused, as Databricks rejects it",
            setup: &["CREATE TABLE t (a INT NOT NULL, CONSTRAINT k PRIMARY KEY (a))"],
            statements: &["ALTER TABLE t ADD CONSTRAINT j PRIMARY KEY (a)"],
            expected_statements: &[],
            expected_refusal: "rejects a second",
        },
        EffectTestCase {
            description: "dropping a constraint the table lacks, without IF EXISTS, is refused",
            setup: &["CREATE TABLE t (a INT NOT NULL)"],
            statements: &["ALTER TABLE t DROP CONSTRAINT k"],
            expected_statements: &[],
            expected_refusal: "`k` is no constraint of `t`",
        },
        EffectTestCase {
            description: "dropping a column without column mapping is refused, as Databricks rejects it",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["ALTER TABLE t DROP COLUMN b"],
            expected_statements: &[],
            expected_refusal: "names no columns by name in its files",
        },
        EffectTestCase {
            description: "dropping a table a view may read is refused, as Databricks binds the view when created",
            setup: &["CREATE TABLE t (a INT)", "CREATE VIEW v AS SELECT a FROM t"],
            statements: &["DROP TABLE t"],
            expected_statements: &[],
            expected_refusal: "a view may read the table",
        },
        EffectTestCase {
            description: "a property of the user's own changes nothing DuckDB stores, LIKE copies the columns",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &[
                "COMMENT ON TABLE t IS 'k'",
                "ALTER TABLE t SET TBLPROPERTIES ('note' = 'x')",
                "CREATE TABLE u LIKE t",
            ],
            expected_statements: &[
                "COMMENT ON TABLE \"t\" IS 'k'",
                "CHECKPOINT",
                "CREATE TABLE \"u\" (\"a\" INTEGER)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a reserved property key is refused, as no rule shows what it changes",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["ALTER TABLE t SET TBLPROPERTIES ('delta.appendOnly' = 'true')"],
            expected_statements: &[],
            expected_refusal: "`delta.appendOnly`",
        },
        EffectTestCase {
            description: "partition columns that are not the last ones are refused",
            setup: &["CREATE TABLE t (a INT, b INT) PARTITIONED BY (a)"],
            statements: &["INSERT INTO t VALUES (1, 2)"],
            expected_statements: &[],
            expected_refusal: "partition columns that are not the last ones",
        },
        EffectTestCase {
            description: "a session variable is a DuckDB variable of its declared type, its default kept",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &[
                "DECLARE VARIABLE x INT DEFAULT 1",
                "SET VAR x = x + 1",
                "INSERT INTO t VALUES (x)",
                "SET VARIABLE x = DEFAULT",
                "DROP TEMPORARY VARIABLE x",
            ],
            expected_statements: &[
                "SET VARIABLE x = 1",
                "SET VARIABLE x = (CAST(getvariable('x') AS INTEGER) + 1)",
                "INSERT INTO \"t\" VALUES (CAST(getvariable('x') AS INTEGER))",
                "SET VARIABLE x = 1",
                "RESET VARIABLE x",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "SET VAR of a list from a query sets each variable from its column of the one row",
            setup: &[],
            statements: &[
                "DECLARE VARIABLE x INT",
                "DECLARE VARIABLE y STRING",
                "SET VAR (x, y) = (SELECT 2 AS p, 'b' AS q)",
            ],
            expected_statements: &[
                "SET VARIABLE x = CAST(NULL AS INTEGER)",
                "SET VARIABLE y = CAST(NULL AS VARCHAR)",
                "SET VARIABLE x = (SELECT \"p\" FROM (SELECT 2 AS \"p\", 'b' AS \"q\") AS \"sqlbabel_set_row\"); \
                 SET VARIABLE y = (SELECT \"q\" FROM (SELECT 2 AS \"p\", 'b' AS \"q\") AS \"sqlbabel_set_row\")",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "SET TIMEZONE = takes a zone name without quotes",
            setup: &[],
            statements: &["SET TIMEZONE = Asia/Tokyo"],
            expected_statements: &["SET TimeZone = 'Asia/Tokyo'"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a quoted SET TIMEZONE = value is refused, as Databricks reads the quotes as part of the zone",
            setup: &[],
            statements: &["SET TIMEZONE = 'Asia/Tokyo'"],
            expected_statements: &[],
            expected_refusal: "reads the quotes as part of the zone",
        },
        EffectTestCase {
            description: "a zone name both read alike is set, an offset refused",
            setup: &[],
            statements: &["SET TIME ZONE 'America/New_York'", "SET TIME ZONE '+02:00'"],
            expected_statements: &[],
            expected_refusal: "`+02:00` is no zone name",
        },
        EffectTestCase {
            description: "seconds written as a time once the script sets UTC again convert",
            setup: &["CREATE TABLE log (z STRING)"],
            statements: &[
                "SET TIME ZONE 'Asia/Kolkata'",
                "SET TIME ZONE 'Etc/UTC'",
                "INSERT INTO log SELECT from_unixtime(0) AS z",
            ],
            expected_statements: &[
                "SET TimeZone = 'Asia/Kolkata'",
                "SET TimeZone = 'Etc/UTC'",
                "INSERT INTO \"log\" SELECT CASE WHEN CAST(0 AS BIGINT) IS NULL THEN NULL \
                 WHEN CAST(0 AS BIGINT) BETWEEN -62135596800 AND 253402300799 \
                 AND year((make_timestamp(CAST(0 AS BIGINT) * 1000000) AT TIME ZONE 'UTC')) BETWEEN 1 AND 9999 \
                 THEN strftime((make_timestamp(CAST(0 AS BIGINT) * 1000000) AT TIME ZONE 'UTC'), '%Y-%m-%d %H:%M:%S') \
                 ELSE CAST(error('the year of the time is outside those no rule shows Databricks writing') AS VARCHAR) END AS \"z\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "the session zone read and a number stored after the script sets a zone other than UTC convert",
            setup: &["CREATE TABLE log (z STRING, n INT)"],
            statements: &[
                "SET TIME ZONE 'Asia/Kolkata'",
                "INSERT INTO log SELECT current_timezone() AS z, abs(-7) AS n",
            ],
            expected_statements: &[
                "SET TimeZone = 'Asia/Kolkata'",
                "INSERT INTO \"log\" SELECT current_setting('TimeZone') AS \"z\", abs(-7) AS \"n\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a rolled-back insert into a table committed through the catalog",
            setup: &[
                "CREATE TABLE t (a INT) TBLPROPERTIES ('delta.feature.catalogManaged' = 'supported')",
            ],
            statements: &["BEGIN TRANSACTION", "INSERT INTO t VALUES (1)", "ROLLBACK"],
            expected_statements: &[
                "BEGIN TRANSACTION",
                "INSERT INTO \"t\" VALUES (1)",
                "ROLLBACK",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a transaction writing a table not committed through the catalog is refused, as Databricks rejects it",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["BEGIN TRANSACTION", "INSERT INTO t VALUES (1)", "COMMIT"],
            expected_statements: &[],
            expected_refusal: "does not commit through the catalog",
        },
        EffectTestCase {
            description: "DDL inside a transaction is refused, as Databricks runs none there",
            setup: &[],
            statements: &["BEGIN TRANSACTION", "CREATE TABLE t (a INT)", "COMMIT"],
            expected_statements: &[],
            expected_refusal: "no DDL",
        },
        EffectTestCase {
            description: "a transaction left open is refused, as what it commits is unknown",
            setup: &[],
            statements: &["BEGIN TRANSACTION"],
            expected_statements: &[],
            expected_refusal: "inside an open transaction",
        },
        EffectTestCase {
            description: "an insert into a table no statement defines is refused, naming the table",
            setup: &[],
            statements: &["INSERT INTO t VALUES (1)"],
            expected_statements: &[],
            expected_refusal: "this script doesn't define the table or view `t`",
        },
        EffectTestCase {
            description: "settings that change only how the warehouse splits files, caches results or labels queries convert to nothing",
            setup: &[],
            statements: &[
                "SET USE_CACHED_RESULT = false",
                "SET max_file_partition_bytes = 128m",
                "SET QUERY_TAGS['team'] = 'eng'",
                "RESET USE_CACHED_RESULT",
            ],
            expected_statements: &["CHECKPOINT", "CHECKPOINT", "CHECKPOINT", "CHECKPOINT"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "ANSI mode changes what casts and arithmetic return, which DuckDB does not follow, so a statement after it is refused",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["SET ANSI_MODE = false", "INSERT INTO t VALUES (1)"],
            expected_statements: &[],
            expected_refusal: "after SET ANSI_MODE changed how Databricks evaluates it",
        },
        EffectTestCase {
            description: "the time parser policy changes how texts read as times, so a statement after it is refused",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &[
                "SET LEGACY_TIME_PARSER_POLICY = LEGACY",
                "INSERT INTO t VALUES (1)",
            ],
            expected_statements: &[],
            expected_refusal: "after SET LEGACY_TIME_PARSER_POLICY changed how Databricks evaluates it",
        },
        EffectTestCase {
            description: "a session collation other than UTF8_LCASE or UTF8_BINARY is refused",
            setup: &[],
            statements: &["SET COLLATION UNICODE_CI"],
            expected_statements: &[],
            expected_refusal: "no rule compares under the collation `UNICODE_CI`",
        },
        EffectTestCase {
            description: "resetting a setting that changes results is refused",
            setup: &[],
            statements: &["RESET ANSI_MODE"],
            expected_statements: &[],
            expected_refusal: "no rule converts resetting `ANSI_MODE`",
        },
        EffectTestCase {
            description: "a value Databricks may reject for an inert setting is refused, not dropped",
            setup: &[],
            statements: &["SET USE_CACHED_RESULT = maybe"],
            expected_statements: &[],
            expected_refusal: "a value Databricks may reject",
        },
        EffectTestCase {
            description: "an inert setting whose value runs on into more text is refused",
            setup: &[],
            statements: &["SET use_cached_result = FALSE, TIME ZONE 'UTC'"],
            expected_statements: &[],
            expected_refusal: "a value Databricks may reject",
        },
        EffectTestCase {
            description: "MAX_PARTITION_BYTES is refused, as a SQL warehouse rejects it",
            setup: &[],
            statements: &["SET MAX_PARTITION_BYTES = 64mb"],
            expected_statements: &[],
            expected_refusal: "no rule converts the setting `MAX_PARTITION_BYTES`",
        },
        EffectTestCase {
            description: "CACHE TABLE and REFRESH FUNCTION are refused, as a SQL warehouse rejects them",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["CACHE TABLE t"],
            expected_statements: &[],
            expected_refusal: "runs only on classic compute",
        },
        EffectTestCase {
            description: "a byte size in an unknown unit is refused",
            setup: &[],
            statements: &["SET MAX_FILE_PARTITION_BYTES = 128x"],
            expected_statements: &[],
            expected_refusal: "a value Databricks may reject",
        },
        EffectTestCase {
            description: "REPLACE USING deletes the rows whose column equals a row of the query's, then inserts the query's rows",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO t REPLACE USING (a) SELECT * FROM u"],
            expected_statements: &[
                "BEGIN TRANSACTION; DELETE FROM \"t\" AS \"t\" WHERE EXISTS (SELECT 1 FROM (SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"u\") AS \"sqlbabel_replace_source\" WHERE (\"t\".\"a\" = \"sqlbabel_replace_source\".\"a\")); SET VARIABLE sqlbabel_inserted_rows = (SELECT count(*) FROM (SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"u\")); INSERT INTO \"t\" SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"u\"; COMMIT; SELECT CAST(getvariable('sqlbabel_inserted_rows') AS BIGINT) AS \"Count\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "REPLACE ON BY NAME matches by its condition, reading the query by the relation it selects from",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &[
                "INSERT INTO t AS x BY NAME REPLACE ON x.a <=> y.a SELECT b, a FROM u AS y",
            ],
            expected_statements: &[
                "BEGIN TRANSACTION; DELETE FROM \"t\" AS \"x\" WHERE EXISTS (SELECT 1 FROM (SELECT \"b\" AS \"b\", \"a\" AS \"a\" FROM \"u\" AS \"y\") AS \"y\" WHERE (\"x\".\"a\" IS NOT DISTINCT FROM \"y\".\"a\")); SET VARIABLE sqlbabel_inserted_rows = (SELECT count(*) FROM (SELECT \"b\" AS \"b\", \"a\" AS \"a\" FROM \"u\" AS \"y\")); INSERT INTO \"t\" BY NAME SELECT \"b\" AS \"b\", \"a\" AS \"a\" FROM \"u\" AS \"y\"; COMMIT; SELECT CAST(getvariable('sqlbabel_inserted_rows') AS BIGINT) AS \"Count\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "REPLACE inside a transaction the case opened is refused, as its delete and insert run in a transaction of their own",
            setup: &[
                "CREATE TABLE t (a INT, b STRING) TBLPROPERTIES ('delta.feature.catalogManaged' = 'supported')",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &[
                "BEGIN TRANSACTION",
                "INSERT INTO t REPLACE USING (a) SELECT * FROM u",
            ],
            expected_statements: &[],
            expected_refusal: "inside a transaction the case opened",
        },
        EffectTestCase {
            description: "REPLACE ON over a join is refused, as no receipt shows which rows its condition names",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO t AS x REPLACE ON x.a = u.a SELECT * FROM u JOIN t ON true"],
            expected_statements: &[],
            expected_refusal: "no rule shows which rows REPLACE ON names",
        },
        EffectTestCase {
            description: "REPLACE with a query reading the table is refused, as DuckDB reads the query again after the delete",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO t REPLACE USING (a) SELECT a + 1 AS a, b FROM t"],
            expected_statements: &[],
            expected_refusal: "a query that reads the table or a view",
        },
        EffectTestCase {
            description: "REPLACE USING with a column list is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO t (a, b) REPLACE USING (a) SELECT * FROM u"],
            expected_statements: &[],
            expected_refusal: "REPLACE with a column list",
        },
        EffectTestCase {
            description: "REPLACE USING of a column the query does not write is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO t REPLACE USING (c) SELECT * FROM u"],
            expected_statements: &[],
            expected_refusal: "`c` is no column of the query",
        },
        EffectTestCase {
            description: "an INSERT writes an unaliased computed column by position, so it needs no name",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO t SELECT a + 10, b FROM u"],
            expected_statements: &[
                "INSERT INTO \"t\" SELECT (\"a\" + 10) AS \"sqlbabel_column_0\", \"b\" AS \"b\" FROM \"u\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "EXECUTE IMMEDIATE of a string literal converts the statement it holds",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &["EXECUTE IMMEDIATE 'UPDATE t SET a = a * 2'"],
            expected_statements: &["UPDATE \"t\" SET \"a\" = (\"a\" * 2)"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "EXECUTE IMMEDIATE with USING is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &["EXECUTE IMMEDIATE 'INSERT INTO t VALUES (?, ?)' USING 1, 'x'"],
            expected_statements: &[],
            expected_refusal: "EXECUTE IMMEDIATE of anything but one string literal",
        },
        EffectTestCase {
            description: "a function of a UTF8_LCASE column is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO s1.u SELECT a, upper(b) FROM s1.t"],
            expected_statements: &[],
            expected_refusal: "no rule converts this read of a UTF8_LCASE column",
        },
        EffectTestCase {
            description: "an aggregate of a UTF8_LCASE column is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO s1.u SELECT a, max(b) FROM s1.t GROUP BY a"],
            expected_statements: &[],
            expected_refusal: "no rule converts this read of a UTF8_LCASE column",
        },
        EffectTestCase {
            description: "GROUP BY a UTF8_LCASE column is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO s1.u SELECT min(a), b FROM s1.t GROUP BY b"],
            expected_statements: &[],
            expected_refusal: "no rule converts this read of a UTF8_LCASE column",
        },
        EffectTestCase {
            description: "DISTINCT over a UTF8_LCASE column is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO s1.u SELECT DISTINCT a, b FROM s1.t"],
            expected_statements: &[],
            expected_refusal: "no rule converts this read of a UTF8_LCASE column",
        },
        EffectTestCase {
            description: "a UNION over a UTF8_LCASE column is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO s1.u SELECT * FROM s1.t UNION SELECT * FROM s1.u"],
            expected_statements: &[],
            expected_refusal: "no rule converts this read of a UTF8_LCASE column",
        },
        EffectTestCase {
            description: "a join on UTF8_LCASE columns is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO s1.u SELECT t.a, t.b FROM s1.t JOIN s1.u ON t.b = u.b"],
            expected_statements: &[],
            expected_refusal: "no rule converts this read of a UTF8_LCASE column",
        },
        EffectTestCase {
            description: "a join USING a UTF8_LCASE column is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO s1.u SELECT a, b FROM s1.t JOIN s1.u USING (b)"],
            expected_statements: &[],
            expected_refusal: "no rule converts this read of a UTF8_LCASE column",
        },
        EffectTestCase {
            description: "LIKE on a UTF8_LCASE column is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO s1.u SELECT a, b FROM s1.t WHERE b LIKE 'x%'"],
            expected_statements: &[],
            expected_refusal: "no rule converts this read of a UTF8_LCASE column",
        },
        EffectTestCase {
            description: "IN on a UTF8_LCASE column is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO s1.u SELECT a, b FROM s1.t WHERE b IN ('x', 'y')"],
            expected_statements: &[],
            expected_refusal: "no rule converts this read of a UTF8_LCASE column",
        },
        EffectTestCase {
            description: "ORDER BY a UTF8_LCASE column is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO s1.u SELECT a, b FROM s1.t ORDER BY b"],
            expected_statements: &[],
            expected_refusal: "no rule converts this read of a UTF8_LCASE column",
        },
        EffectTestCase {
            description: "a UTF8_LCASE column compared under an explicit COLLATE is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &[
                "INSERT INTO s1.u SELECT a, b FROM s1.t WHERE b = 'x' COLLATE UTF8_BINARY",
            ],
            expected_statements: &[],
            expected_refusal: "under an explicit COLLATE",
        },
        EffectTestCase {
            description: "an ordering comparison of a UTF8_LCASE column is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO s1.u SELECT a, b FROM s1.t WHERE b < 'x'"],
            expected_statements: &[],
            expected_refusal: "no rule converts lt of a UTF8_LCASE column",
        },
        EffectTestCase {
            description: "a column created before ALTER SCHEMA ... DEFAULT COLLATION keeps its binary collation",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE SCHEMA s1",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "ALTER SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO t SELECT a, b FROM s1.t WHERE b = 'x'"],
            expected_statements: &[
                "INSERT INTO \"t\" SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"s1\".\"t\" AS \"t\" WHERE (\"b\" = 'x')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a table of a schema the script did not create is refused, its collation unknown",
            setup: &[],
            statements: &["CREATE TABLE x.t (a INT)"],
            expected_statements: &[],
            expected_refusal: "doesn't create the schema `x`",
        },
        EffectTestCase {
            description: "a table copied into a UTF8_LCASE schema is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["CREATE TABLE s1.v AS SELECT * FROM s1.t"],
            expected_statements: &[],
            expected_refusal: "which collation a table copied or selected into a UTF8_LCASE schema",
        },
        EffectTestCase {
            description: "a call of a SQL function is inlined, each argument cast to its parameter's type and the body to the return type",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE FUNCTION f(a INT DEFAULT 5) RETURNS INT RETURN a + 1",
            ],
            statements: &["INSERT INTO t VALUES (f(2), 'f'), (f(), 'd')"],
            expected_statements: &[
                "INSERT INTO \"t\" VALUES ((CAST(((CAST(2 AS INTEGER)) + 1) AS INTEGER)), 'f'), ((CAST(((CAST(5 AS INTEGER)) + 1) AS INTEGER)), 'd')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a SQL table function in FROM is inlined as an aliased subquery",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE FUNCTION f1(n INT) RETURNS TABLE (c INT) RETURN SELECT n UNION ALL SELECT n + 1",
            ],
            statements: &["INSERT INTO t SELECT c, 'tf' FROM f1(3)"],
            expected_statements: &[
                "INSERT INTO \"t\" SELECT \"c\" AS \"c\", 'tf' AS \"sqlbabel_column_1\" FROM ((SELECT (CAST((CAST(3 AS INTEGER)) AS INTEGER)) AS \"c\") UNION ALL (SELECT (CAST(((CAST(3 AS INTEGER)) + 1) AS INTEGER)) AS \"c\")) AS \"f1\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a SQL function passed a column is refused, as only literals bind to its parameters",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE FUNCTION f(a INT DEFAULT 5) RETURNS INT RETURN a + 1",
            ],
            statements: &["UPDATE t SET a = f(a)"],
            expected_statements: &[],
            expected_refusal: "an argument other than a literal it stores",
        },
        EffectTestCase {
            description: "a function named as a built-in is refused, as Databricks calls the built-in",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["CREATE FUNCTION upper(x STRING) RETURNS STRING RETURN x"],
            expected_statements: &[],
            expected_refusal: "is a built-in function's name",
        },
        EffectTestCase {
            description: "a function body whose type the return type does not store is refused",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["CREATE FUNCTION f(a INT) RETURNS TINYINT RETURN a + 1"],
            expected_statements: &[],
            expected_refusal: "declared to return TINYINT",
        },
        EffectTestCase {
            description: "CLONE copies the source's rows as CREATE TABLE AS",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &["CREATE TABLE c SHALLOW CLONE t"],
            expected_statements: &["CREATE TABLE \"c\" AS SELECT * FROM \"t\""],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a shallow clone of a shallow clone is refused, as Unity Catalog rejects it",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE c SHALLOW CLONE t",
            ],
            statements: &["CREATE TABLE d SHALLOW CLONE c"],
            expected_statements: &[],
            expected_refusal: "does not clone shallowly",
        },
        EffectTestCase {
            description: "a deep clone of a shallow clone copies its rows",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE c SHALLOW CLONE t",
            ],
            statements: &["CREATE TABLE d DEEP CLONE c"],
            expected_statements: &["CREATE TABLE \"d\" AS SELECT * FROM \"c\""],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "CREATE OR REPLACE over a shallow clone is refused, as Unity Catalog rejects it",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE c SHALLOW CLONE t",
            ],
            statements: &["CREATE OR REPLACE TABLE c (a INT)"],
            expected_statements: &[],
            expected_refusal: "does not replace",
        },
        EffectTestCase {
            description: "a column default calling a SQL function the case created is refused, as Databricks allows only built-in functions there",
            setup: &["CREATE FUNCTION f() RETURNS INT RETURN 5"],
            statements: &[
                "CREATE TABLE t (a INT DEFAULT f()) TBLPROPERTIES ('delta.feature.allowColumnDefaults' = 'supported')",
            ],
            expected_statements: &[],
            expected_refusal: "calls only built-in functions",
        },
        EffectTestCase {
            description: "SET DEFAULT calling a SQL function the case created is refused",
            setup: &[
                "CREATE FUNCTION f() RETURNS INT RETURN 5",
                "CREATE TABLE t (a INT) TBLPROPERTIES ('delta.feature.allowColumnDefaults' = 'supported')",
            ],
            statements: &["ALTER TABLE t ALTER COLUMN a SET DEFAULT f()"],
            expected_statements: &[],
            expected_refusal: "calls only built-in functions",
        },
        EffectTestCase {
            description: "ANALYZE TABLE and REFRESH TABLE change no rows",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE u (a INT, b STRING)",
            ],
            statements: &["ANALYZE TABLE t COMPUTE STATISTICS", "REFRESH TABLE t"],
            expected_statements: &["CHECKPOINT", "CHECKPOINT"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "GROUP BY the position of a UTF8_LCASE column is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO s1.u SELECT min(a), b FROM s1.t GROUP BY 2"],
            expected_statements: &[],
            expected_refusal: "no rule converts this read of a UTF8_LCASE column",
        },
        EffectTestCase {
            description: "GROUP BY ALL over a UTF8_LCASE column is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO s1.u SELECT min(a), b FROM s1.t GROUP BY ALL"],
            expected_statements: &[],
            expected_refusal: "no rule converts this read of a UTF8_LCASE column",
        },
        EffectTestCase {
            description: "ORDER BY the position of a UTF8_LCASE column is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO s1.u SELECT a, b FROM s1.t ORDER BY 2"],
            expected_statements: &[],
            expected_refusal: "no rule converts this read of a UTF8_LCASE column",
        },
        EffectTestCase {
            description: "ORDER BY ALL over a UTF8_LCASE column is refused",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &["INSERT INTO s1.u SELECT a, b FROM s1.t ORDER BY ALL"],
            expected_statements: &[],
            expected_refusal: "no rule converts this read of a UTF8_LCASE column",
        },
        EffectTestCase {
            description: "a view calling a SQL function the case created is refused, as Databricks resolves the function each time the view is read",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE FUNCTION f(a INT) RETURNS INT RETURN a + 1",
            ],
            statements: &["CREATE VIEW v AS SELECT f(a) AS c FROM t"],
            expected_statements: &[],
            expected_refusal: "no rule converts a view that calls a SQL function the case created",
        },
        EffectTestCase {
            description: "a MERGE into an unaliased table of a schema reads the table by the last part of its name",
            setup: &[
                "CREATE SCHEMA s1",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, b STRING)",
            ],
            statements: &[
                "MERGE INTO s1.t USING s1.u ON t.a = u.a WHEN MATCHED THEN UPDATE SET b = u.b",
            ],
            expected_statements: &[
                "MERGE INTO \"s1\".\"t\" AS \"t\" USING \"s1\".\"u\" AS \"u\" ON (\"t\".\"a\" = \"u\".\"a\") WHEN MATCHED THEN UPDATE SET \"b\" = \"u\".\"b\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "an UPDATE of an unaliased table of a schema reads the table by the last part of its name",
            setup: &["CREATE SCHEMA s1", "CREATE TABLE s1.t (a INT, b STRING)"],
            statements: &["UPDATE s1.t SET b = 'x' WHERE t.a = 1"],
            expected_statements: &["UPDATE \"s1\".\"t\" SET \"b\" = 'x' WHERE (\"a\" = 1)"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "an INSERT of a generator in the SELECT list keeps the generator's own column names",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["INSERT INTO t SELECT EXPLODE(ARRAY(1, 2))"],
            expected_statements: &[
                "INSERT INTO \"t\" SELECT \"__select_generator\".\"col\" AS \"col\" FROM (SELECT unnest([1, 2]) AS \"col\", generate_subscripts([1, 2], 1) AS \"__position\") AS \"__select_generator\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a STRING column added to a table of a schema is refused, as no receipt shows its collation",
            setup: &["CREATE SCHEMA s1", "CREATE TABLE s1.t (a INT)"],
            statements: &["ALTER TABLE s1.t ADD COLUMN b STRING"],
            expected_statements: &[],
            expected_refusal: "no rule shows which collation a STRING column added",
        },
        EffectTestCase {
            description: "an INT column added to a table of a schema converts",
            setup: &["CREATE SCHEMA s1", "CREATE TABLE s1.t (a INT)"],
            statements: &["ALTER TABLE s1.t ADD COLUMN b INT"],
            expected_statements: &["ALTER TABLE \"s1\".\"t\" ADD COLUMN \"b\" INTEGER"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "CREATE SCHEMA of a schema DuckDB or Databricks holds already is refused",
            setup: &[],
            statements: &["CREATE SCHEMA default"],
            expected_statements: &[],
            expected_refusal: "exists before the case runs",
        },
        EffectTestCase {
            description: "SHOW SCHEMAS LIKE one plain name lists that schema alone, by DuckDB's catalog",
            setup: &["CREATE SCHEMA s1"],
            statements: &["SHOW SCHEMAS LIKE 's1'"],
            expected_statements: &[
                "SELECT schema_name AS \"databaseName\" FROM information_schema.schemata \
                WHERE catalog_name = current_database() AND lower(schema_name) = 's1' ORDER BY 1",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "SHOW DATABASES LIKE a schema the script creates only later is SHOW SCHEMAS LIKE",
            setup: &[],
            statements: &["SHOW DATABASES LIKE 's2'", "CREATE DATABASE s2"],
            expected_statements: &[
                "SELECT schema_name AS \"databaseName\" FROM information_schema.schemata \
                WHERE catalog_name = current_database() AND lower(schema_name) = 's2' ORDER BY 1",
                "CREATE SCHEMA \"s2\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "SHOW SCHEMAS without LIKE is refused, as it lists schemas the case did not create",
            setup: &[],
            statements: &["SHOW SCHEMAS"],
            expected_statements: &[],
            expected_refusal: "no rule converts SHOW SCHEMAS but of LIKE one plain name",
        },
        EffectTestCase {
            description: "SHOW SCHEMAS LIKE a wildcard pattern is refused",
            setup: &[],
            statements: &["SHOW SCHEMAS LIKE 's*'"],
            expected_statements: &[],
            expected_refusal: "`s*` is no lower-case plain name",
        },
        EffectTestCase {
            description: "SHOW SCHEMAS LIKE a schema both engines hold is refused",
            setup: &[],
            statements: &["SHOW SCHEMAS LIKE 'default'"],
            expected_statements: &[],
            expected_refusal: "no rule converts SHOW SCHEMAS but of LIKE one plain name",
        },
        EffectTestCase {
            description: "SHOW SCHEMAS in another catalog is refused",
            setup: &[],
            statements: &["SHOW SCHEMAS IN c1 LIKE 's1'"],
            expected_statements: &[],
            expected_refusal: "scope",
        },
        EffectTestCase {
            description: "SHOW TABLES LIKE of a plain name lists the tables of the case's schema it matches",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["SHOW TABLES LIKE 't'"],
            expected_statements: &[
                "SELECT table_schema AS \"database\", table_name AS \"tableName\", false AS \"isTemporary\" FROM information_schema.tables WHERE table_catalog = current_database() AND table_schema = current_schema() AND regexp_full_match(lower(table_name), '(t)') ORDER BY 2",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "CREATE SCHEMA IF NOT EXISTS of a schema the case created is DuckDB's own IF NOT EXISTS",
            setup: &["CREATE SCHEMA s1"],
            statements: &["CREATE SCHEMA IF NOT EXISTS s1"],
            expected_statements: &["CREATE SCHEMA IF NOT EXISTS \"s1\""],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "CREATE SCHEMA IF NOT EXISTS of a new schema creates it",
            setup: &[],
            statements: &[
                "CREATE SCHEMA IF NOT EXISTS s1",
                "CREATE TABLE s1.u (a INT)",
            ],
            expected_statements: &[
                "CREATE SCHEMA IF NOT EXISTS \"s1\"",
                "CREATE TABLE \"s1\".\"u\" (\"a\" INTEGER)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a temporary table is created, dropped from DuckDB's temp catalog, and created again",
            setup: &[],
            statements: &[
                "CREATE TEMPORARY TABLE u (a INT)",
                "DROP TEMPORARY TABLE u",
                "CREATE TEMPORARY TABLE u (a INT)",
                "INSERT INTO u VALUES (6)",
            ],
            expected_statements: &[
                "CREATE TEMPORARY TABLE \"u\" (\"a\" INTEGER)",
                "DROP TABLE temp.\"u\"",
                "CREATE TEMPORARY TABLE \"u\" (\"a\" INTEGER)",
                "INSERT INTO \"u\" VALUES (6)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DROP TEMP TABLE IF EXISTS of a missing table drops nothing in DuckDB's temp catalog",
            setup: &["CREATE TABLE u (a INT)"],
            statements: &["DROP TEMP TABLE IF EXISTS v"],
            expected_statements: &["DROP TABLE IF EXISTS temp.\"v\""],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DROP TEMPORARY TABLE of a lasting table is refused, as Databricks raises",
            setup: &["CREATE TABLE u (a INT)"],
            statements: &["DROP TEMPORARY TABLE u"],
            expected_statements: &[],
            expected_refusal: "is no temporary table the case created",
        },
        EffectTestCase {
            description: "DROP TABLE of a temporary table is refused, as no recording shows it",
            setup: &["CREATE TEMPORARY TABLE u (a INT)"],
            statements: &["DROP TABLE u"],
            expected_statements: &[],
            expected_refusal: "is a temporary table",
        },
        EffectTestCase {
            description: "an UPDATE of a temporary table is refused, as no recording shows it",
            setup: &["CREATE TEMPORARY TABLE u (a INT)"],
            statements: &["UPDATE u SET a = 1"],
            expected_statements: &[],
            expected_refusal: "is a temporary table",
        },
        EffectTestCase {
            description: "CREATE TEMPORARY TABLE of a name the case uses is refused",
            setup: &["CREATE TABLE u (a INT)"],
            statements: &["CREATE TEMPORARY TABLE u (a INT)"],
            expected_statements: &[],
            expected_refusal: "temporary table other than by a new name",
        },
        EffectTestCase {
            description: "SHOW SCHEMAS LIKE a schema the script never creates is refused, as its result depends on schemas outside the case",
            setup: &[],
            statements: &["SHOW SCHEMAS LIKE 'sales'"],
            expected_statements: &[],
            expected_refusal: "LIKE one plain name the script creates",
        },
        EffectTestCase {
            description: "a lasting view over a temporary table raises, as Databricks rejects it once the query resolves",
            setup: &["CREATE TEMPORARY TABLE u (a INT)"],
            statements: &["CREATE VIEW v AS SELECT * FROM u"],
            expected_statements: &[
                "SELECT error('statement unsupported: the lasting view `v` reads a temporary table')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a view over a temporary table whose query does not resolve is refused, as Databricks raises another error first",
            setup: &["CREATE TEMPORARY TABLE u (a INT)"],
            statements: &["CREATE VIEW v AS SELECT b FROM u"],
            expected_statements: &[],
            expected_refusal: "`b` names no column the query reads",
        },
        EffectTestCase {
            description: "a view over a temporary table whose query defines common tables is refused, as one may take the table's name",
            setup: &["CREATE TEMPORARY TABLE u (a INT)"],
            statements: &["CREATE VIEW v AS WITH w AS (SELECT a FROM u) SELECT a FROM w"],
            expected_statements: &[],
            expected_refusal: "whose query defines common tables",
        },
        EffectTestCase {
            description: "a view replaced by a query over a temporary table is refused",
            setup: &[
                "CREATE TABLE t (a INT)",
                "CREATE VIEW v AS SELECT a FROM t",
                "CREATE TEMPORARY TABLE u (a INT)",
            ],
            statements: &["ALTER VIEW v AS SELECT a FROM t JOIN u USING (a)"],
            expected_statements: &[],
            expected_refusal: "a view over a temporary table",
        },
        EffectTestCase {
            description: "a CLONE of a temporary table is refused, as Databricks does not clone one",
            setup: &["CREATE TEMPORARY TABLE u (a INT)"],
            statements: &["CREATE TABLE w CLONE u"],
            expected_statements: &[],
            expected_refusal: "is a temporary table",
        },
        EffectTestCase {
            description: "a table LIKE a temporary table is refused, as no recording shows it",
            setup: &["CREATE TEMPORARY TABLE u (a INT)"],
            statements: &["CREATE TABLE w LIKE u"],
            expected_statements: &[],
            expected_refusal: "is a temporary table",
        },
        EffectTestCase {
            description: "INSERT OVERWRITE into a temporary table is refused, as no recording shows it",
            setup: &["CREATE TEMPORARY TABLE u (a INT)"],
            statements: &["INSERT OVERWRITE u VALUES (1)"],
            expected_statements: &[],
            expected_refusal: "is a temporary table",
        },
        EffectTestCase {
            description: "CREATE TEMPORARY TABLE AS a query is refused",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["CREATE TEMPORARY TABLE u AS SELECT a FROM t"],
            expected_statements: &[],
            expected_refusal: "temporary table other than by a new name",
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
        let converted_statements: Vec<String> = converted
            .as_ref()
            .map_or_else(|_| Vec::new(), |converted| converted.statements.clone());
        let reason: String = converted
            .as_ref()
            .map_or_else(|refusal| refusal.reason.clone(), |_| String::new());
        let expected_statements: Vec<String> = test_case
            .expected_statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        assert_eq!(
            (
                converted_statements,
                reason.contains(test_case.expected_refusal),
                reason.is_empty()
            ),
            (
                expected_statements,
                true,
                test_case.expected_refusal.is_empty()
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_catalogs_schemas_and_use_when_converted_then_names_resolve_where_the_session_is() {
    let test_cases = [
        EffectTestCase {
            description: "a view in a schema the case created is created there and read by its qualified name",
            setup: &["CREATE TABLE t (a INT, b STRING)", "CREATE SCHEMA s1"],
            statements: &[
                "CREATE VIEW s1.v1 AS SELECT a, b FROM t WHERE a > 1",
                "INSERT INTO t SELECT a + 10, b FROM s1.v1",
            ],
            expected_statements: &[
                "CREATE VIEW \"s1\".\"v1\" AS SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"t\" WHERE (\"a\" > 1)",
                "INSERT INTO \"t\" SELECT (\"a\" + 10) AS \"sqlbabel_column_0\", \"b\" AS \"b\" FROM \"s1\".\"v1\" AS \"v1\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a view in a schema the case did not create is refused",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["CREATE VIEW s9.v1 AS SELECT a FROM t"],
            expected_statements: &[],
            expected_refusal: "an object of another schema",
        },
        EffectTestCase {
            description: "USE of a schema the case created moves the names written without one into it",
            setup: &["CREATE TABLE t (a INT)", "CREATE SCHEMA s1"],
            statements: &[
                "USE SCHEMA s1",
                "CREATE TABLE u (a INT)",
                "INSERT INTO u VALUES (1)",
            ],
            expected_statements: &[
                "USE \"memory\".\"s1\"",
                "CREATE TABLE \"s1\".\"u\" (\"a\" INTEGER)",
                "INSERT INTO \"s1\".\"u\" VALUES (1)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "after USE, a table of the case's own schema no longer resolves",
            setup: &["CREATE TABLE t (a INT)", "CREATE SCHEMA s1"],
            statements: &["USE s1", "INSERT INTO t VALUES (1)"],
            expected_statements: &[],
            expected_refusal: "doesn't define the table or view `s1.t`",
        },
        EffectTestCase {
            description: "after USE, an INSERT of a query, whose reads may resolve otherwise, is refused",
            setup: &["CREATE SCHEMA s1", "CREATE TABLE s1.u (a INT)"],
            statements: &["USE s1", "INSERT INTO u SELECT a FROM u"],
            expected_statements: &[],
            expected_refusal: "after USE moved the session to `s1`",
        },
        EffectTestCase {
            description: "after USE, an UPDATE is refused",
            setup: &["CREATE SCHEMA s1", "CREATE TABLE s1.u (a INT)"],
            statements: &["USE DATABASE s1", "UPDATE u SET a = 1"],
            expected_statements: &[],
            expected_refusal: "after USE moved the session to `s1`",
        },
        EffectTestCase {
            description: "USE CATALOG moves to the catalog's default schema, which its CREATE CATALOG makes in DuckDB",
            setup: &[],
            statements: &[
                "CREATE CATALOG c1 COMMENT 'c'",
                "SET CATALOG c1",
                "CREATE TABLE u (a INT)",
            ],
            expected_statements: &[
                "ATTACH ':memory:' AS \"c1\"; CREATE SCHEMA \"c1\".\"default\"",
                "USE \"c1\".\"default\"",
                "CREATE TABLE \"c1\".\"default\".\"u\" (\"a\" INTEGER)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "USE of a catalog the case did not create is refused",
            setup: &[],
            statements: &["USE CATALOG c9"],
            expected_statements: &[],
            expected_refusal: "doesn't create the catalog `c9`",
        },
        EffectTestCase {
            description: "a schema of a catalog the case created is created there",
            setup: &["CREATE CATALOG c1"],
            statements: &["CREATE SCHEMA c1.s1"],
            expected_statements: &["CREATE SCHEMA \"c1\".\"s1\""],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a schema of a catalog the case did not create is refused",
            setup: &[],
            statements: &["CREATE SCHEMA c9.s1"],
            expected_statements: &[],
            expected_refusal: "a catalog the case did not create",
        },
        EffectTestCase {
            description: "DROP CATALOG without CASCADE, whose effect no recording shows, is refused",
            setup: &["CREATE CATALOG c1"],
            statements: &["DROP CATALOG c1"],
            expected_statements: &[],
            expected_refusal: "without CASCADE",
        },
        EffectTestCase {
            description: "DROP CATALOG of the catalog the session is in is refused, as DuckDB does not detach it",
            setup: &["CREATE CATALOG c1", "USE CATALOG c1"],
            statements: &["DROP CATALOG c1 CASCADE"],
            expected_statements: &[],
            expected_refusal: "the session is in `c1`",
        },
        EffectTestCase {
            description: "DROP SCHEMA without CASCADE of a schema holding a table raises as Databricks does",
            setup: &["CREATE SCHEMA s1", "CREATE TABLE s1.u (a INT)"],
            statements: &["DROP SCHEMA s1"],
            expected_statements: &[
                "SELECT error('argument rejected: DROP SCHEMA without CASCADE of a schema holding objects: `s1`')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DROP SCHEMA CASCADE drops the schema's tables, which no longer resolve",
            setup: &["CREATE SCHEMA s1", "CREATE TABLE s1.u (a INT)"],
            statements: &["DROP DATABASE s1 CASCADE", "INSERT INTO s1.u VALUES (1)"],
            expected_statements: &[],
            expected_refusal: "doesn't define the table or view `s1.u`",
        },
        EffectTestCase {
            description: "DROP SCHEMA of a schema the case did not create is refused",
            setup: &[],
            statements: &["DROP SCHEMA IF EXISTS s9"],
            expected_statements: &[],
            expected_refusal: "doesn't create the schema `s9`",
        },
        EffectTestCase {
            description: "SHOW TABLES with a pattern of more than plain names, `*` and `|` is refused",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["SHOW TABLES LIKE 't_1'"],
            expected_statements: &[],
            expected_refusal: "no rule converts the pattern `t_1`",
        },
        EffectTestCase {
            description: "SHOW TABLES after a temporary table is refused",
            setup: &["CREATE TEMPORARY TABLE u (a INT)"],
            statements: &["SHOW TABLES"],
            expected_statements: &[],
            expected_refusal: "lists a temporary table",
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
            ),
            (
                test_case
                    .expected_statements
                    .iter()
                    .map(|sql| (*sql).to_owned())
                    .collect::<Vec<String>>(),
                true,
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_show_and_describe_when_converted_then_they_return_the_rows_databricks_returns_or_are_refused()
 {
    let test_cases = [
        EffectTestCase {
            description: "DESCRIBE TABLE shows the comment an ALTER COLUMN gave, not the one the table was created with",
            setup: &["CREATE TABLE t (a INT COMMENT 'k', b DECIMAL(10,2))"],
            statements: &[
                "ALTER TABLE t ALTER COLUMN a COMMENT 'z'",
                "DESCRIBE TABLE t",
            ],
            expected_statements: &[
                "COMMENT ON COLUMN \"t\".\"a\" IS 'z'",
                "SELECT col_name, data_type, comment FROM (VALUES (1, 'a', 'int', 'z'), (2, 'b', 'decimal(10,2)', CAST(NULL AS VARCHAR))) AS described(position, col_name, data_type, comment) ORDER BY position",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DESCRIBE TABLE of a view, whose column comments the catalog does not keep, is refused",
            setup: &["CREATE TABLE t (a INT)", "CREATE VIEW v AS SELECT a FROM t"],
            statements: &["DESCRIBE TABLE v"],
            expected_statements: &[],
            expected_refusal: "`v` is a view",
        },
        EffectTestCase {
            description: "SHOW COLUMNS of a table in a schema the case created reads that schema",
            setup: &["CREATE SCHEMA s1", "CREATE TABLE s1.u (a INT)"],
            statements: &["SHOW COLUMNS IN s1.u"],
            expected_statements: &[
                "SELECT column_name AS col_name FROM information_schema.columns WHERE table_catalog = 'memory' AND table_schema = 's1' AND table_name = 'u' ORDER BY ordinal_position",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DESCRIBE FUNCTION of a function of two parameters, whose layout no recording shows, is refused",
            setup: &["CREATE FUNCTION f(a INT, b INT) RETURNS INT RETURN a + b"],
            statements: &["DESCRIBE FUNCTION f"],
            expected_statements: &[],
            expected_refusal: "other than one parameter",
        },
        EffectTestCase {
            description: "SHOW USER FUNCTIONS after a temporary function is refused",
            setup: &["CREATE TEMPORARY FUNCTION g(x INT) RETURNS INT RETURN x"],
            statements: &["SHOW USER FUNCTIONS"],
            expected_statements: &[],
            expected_refusal: "temporary SQL function",
        },
        EffectTestCase {
            description: "DESCRIBE QUERY of a nested type, which Databricks writes otherwise, is refused",
            setup: &[],
            statements: &["DESCRIBE QUERY SELECT array(1, 2) AS a"],
            expected_statements: &[],
            expected_refusal: "no rule shows how Databricks describes a ARRAY",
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
            ),
            (
                test_case
                    .expected_statements
                    .iter()
                    .map(|sql| (*sql).to_owned())
                    .collect::<Vec<String>>(),
                true,
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_session_settings_when_converted_then_later_statements_convert_under_them_or_are_refused() {
    let test_cases = [
        EffectTestCase {
            description: "under SET COLLATION UTF8_LCASE, string literals a comparison reads compare by their lower case",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET COLLATION UTF8_LCASE",
                "INSERT INTO t SELECT 3, 'eq' WHERE 'A' = 'a'",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "INSERT INTO \"t\" SELECT 3 AS \"sqlbabel_column_0\", 'eq' AS \"sqlbabel_column_1\" WHERE (lower(replace(replace('A', 'İ', 'i\u{307}'), 'ς', 'σ')) = lower(replace(replace('a', 'İ', 'i\u{307}'), 'ς', 'σ')))",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "under SET COLLATION UTF8_LCASE, a string literal a function reads is refused",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET COLLATION UTF8_LCASE",
                "INSERT INTO t SELECT 3, upper('a')",
            ],
            expected_statements: &[],
            expected_refusal: "the session collation UTF8_LCASE changes",
        },
        EffectTestCase {
            description: "under SET COLLATION UTF8_LCASE, an UPDATE is refused",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["SET COLLATION UTF8_LCASE", "UPDATE t SET b = 'x'"],
            expected_statements: &[],
            expected_refusal: "under the session collation UTF8_LCASE",
        },
        EffectTestCase {
            description: "SET COLLATION UTF8_BINARY restores comparing byte by byte",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET COLLATION UTF8_LCASE",
                "SET COLLATION UTF8_BINARY",
                "UPDATE t SET b = 'x'",
            ],
            expected_statements: &["CHECKPOINT", "CHECKPOINT", "UPDATE \"t\" SET \"b\" = 'x'"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a statement after SET ANSI_MODE is refused until RESET restores it",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &[
                "SET ANSI_MODE = FALSE",
                "RESET ANSI_MODE",
                "INSERT INTO t VALUES (1)",
            ],
            expected_statements: &["CHECKPOINT", "CHECKPOINT", "INSERT INTO \"t\" VALUES (1)"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "RESET TIMEZONE sets DuckDB to the zone a Databricks session starts in",
            setup: &[],
            statements: &["SET TIME ZONE 'America/New_York'", "RESET TIMEZONE"],
            expected_statements: &[
                "SET TimeZone = 'America/New_York'",
                "SET TimeZone = 'Etc/UTC'",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a statement timeout beyond the 48 hours Databricks accepts is refused",
            setup: &[],
            statements: &["SET STATEMENT_TIMEOUT = 172801"],
            expected_statements: &[],
            expected_refusal: "a value Databricks may reject",
        },
        EffectTestCase {
            description: "TO_DATE of a day its month does not hold raises as Databricks fails to parse it",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "INSERT INTO t SELECT 2, CAST(to_date('2026-02-30', 'yyyy-MM-dd') AS STRING)",
            ],
            expected_statements: &[],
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
        let written = converted.map_or_else(|_| Vec::new(), |converted| converted.statements);
        match test_case.description.starts_with("TO_DATE") {
            true => assert!(
                written.concat().contains("invalid timestamp field format"),
                "{}: {written:?} {reason}",
                test_case.description
            ),
            false => assert_eq!(
                (written, reason.contains(test_case.expected_refusal)),
                (
                    test_case
                        .expected_statements
                        .iter()
                        .map(|sql| (*sql).to_owned())
                        .collect::<Vec<String>>(),
                    true,
                ),
                "{}: {reason}",
                test_case.description
            ),
        }
    }
}

#[test]
fn given_informational_keys_and_rejected_statements_when_converted_then_they_change_nothing_or_raise_as_databricks()
 {
    const KEYED: &str = "CREATE TABLE p (a INT NOT NULL, CONSTRAINT p_pk PRIMARY KEY (a))";
    const MANAGED: &str = "CREATE TABLE m (a INT, b STRING) TBLPROPERTIES ('delta.feature.catalogManaged' = 'supported')";
    let test_cases = [
        EffectTestCase {
            description: "CREATE MATERIALIZED VIEW stores its query's rows when created, whatever its refresh policy",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "CREATE MATERIALIZED VIEW mv REFRESH POLICY AUTO AS SELECT a, b FROM t WHERE a > 1",
            ],
            expected_statements: &[
                "CREATE TABLE \"mv\" AS SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"t\" WHERE (\"a\" > 1)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "IF NOT EXISTS of a materialized view that exists changes nothing, and OR REPLACE replaces it",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a FROM t",
            ],
            statements: &[
                "CREATE MATERIALIZED VIEW IF NOT EXISTS mv AS SELECT b FROM t",
                "CREATE OR REPLACE MATERIALIZED VIEW mv AS SELECT a + 10 AS a FROM t",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "CREATE OR REPLACE TABLE \"mv\" AS SELECT (\"a\" + 10) AS \"a\" FROM \"t\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a schedule is added, altered and dropped as nothing",
            setup: &[
                "CREATE TABLE t (a INT)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a FROM t",
            ],
            statements: &[
                "ALTER MATERIALIZED VIEW mv ADD SCHEDULE EVERY 1 HOUR",
                "ALTER MATERIALIZED VIEW mv ALTER SCHEDULE EVERY 2 DAYS",
                "ALTER MATERIALIZED VIEW mv DROP SCHEDULE",
            ],
            expected_statements: &["CHECKPOINT", "CHECKPOINT", "CHECKPOINT"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DROP SCHEDULE of a materialized view without one is refused",
            setup: &[
                "CREATE TABLE t (a INT)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a FROM t",
            ],
            statements: &["ALTER MATERIALIZED VIEW mv DROP SCHEDULE"],
            expected_statements: &[],
            expected_refusal: "has no schedule",
        },
        EffectTestCase {
            description: "a schedule beyond the hours Databricks accepts is refused",
            setup: &[
                "CREATE TABLE t (a INT)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a FROM t",
            ],
            statements: &["ALTER MATERIALIZED VIEW mv ADD SCHEDULE EVERY 73 HOURS"],
            expected_statements: &[],
            expected_refusal: "interval Databricks may reject",
        },
        EffectTestCase {
            description: "a read of a materialized view after a write to a table it read is refused until refreshed",
            setup: &[
                "CREATE TABLE t (a INT)",
                "CREATE TABLE log (a INT)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a FROM t",
            ],
            statements: &[
                "DELETE FROM t WHERE a = 1",
                "INSERT INTO log SELECT a FROM mv",
            ],
            expected_statements: &[],
            expected_refusal: "before a refresh",
        },
        EffectTestCase {
            description: "REFRESH MATERIALIZED VIEW runs its query again, so a later read sees the write",
            setup: &[
                "CREATE TABLE t (a INT)",
                "CREATE TABLE log (a INT)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a FROM t WHERE a > 1",
            ],
            statements: &[
                "INSERT INTO t VALUES (4)",
                "REFRESH MATERIALIZED VIEW mv FULL",
                "INSERT INTO log SELECT a FROM mv",
            ],
            expected_statements: &[
                "INSERT INTO \"t\" VALUES (4)",
                "CREATE OR REPLACE TABLE \"mv\" AS SELECT \"a\" AS \"a\" FROM \"t\" WHERE (\"a\" > 1)",
                "INSERT INTO \"log\" SELECT \"a\" AS \"a\" FROM \"mv\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "REFRESH ASYNC, which returns before the refresh ends, is refused",
            setup: &[
                "CREATE TABLE t (a INT)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a FROM t",
            ],
            statements: &["REFRESH MATERIALIZED VIEW mv ASYNC"],
            expected_statements: &[],
            expected_refusal: "no rule reads this REFRESH",
        },
        EffectTestCase {
            description: "an INSERT into a materialized view is refused",
            setup: &[
                "CREATE TABLE t (a INT)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a FROM t",
            ],
            statements: &["INSERT INTO mv VALUES (9)"],
            expected_statements: &[],
            expected_refusal: "is a view",
        },
        EffectTestCase {
            description: "a managed table stored as a Hive format raises, and an INSERT naming it fails as of a missing table",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "CREATE TABLE u (a INT, b STRING) ROW FORMAT DELIMITED FIELDS TERMINATED BY ',' STORED AS TEXTFILE",
                "INSERT INTO u SELECT a, b FROM t",
                "INSERT INTO t SELECT a, b FROM u",
            ],
            expected_statements: &[
                "SELECT error('statement unsupported: a managed table `u` stored in a Hive format')",
                "SELECT * FROM \"u\"",
                "SELECT * FROM \"u\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a Hive-format table replacing another is refused",
            setup: &[],
            statements: &["CREATE OR REPLACE TABLE u (a INT) STORED AS PARQUET"],
            expected_statements: &[],
            expected_refusal: "stored in a Hive format",
        },
        EffectTestCase {
            description: "a column REFERENCES NOT ENFORCED of the referenced key's type tells DuckDB nothing",
            setup: &[KEYED],
            statements: &["CREATE TABLE u (a INT FOREIGN KEY REFERENCES p NOT ENFORCED, b STRING)"],
            expected_statements: &["CREATE TABLE \"u\" (\"a\" INTEGER, \"b\" VARCHAR)"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a foreign key to a table without a primary key is refused",
            setup: &["CREATE TABLE p (a INT NOT NULL)"],
            statements: &["CREATE TABLE u (a INT REFERENCES p (a), b STRING)"],
            expected_statements: &[],
            expected_refusal: "has no primary key",
        },
        EffectTestCase {
            description: "a foreign key Databricks relies on is refused",
            setup: &[KEYED],
            statements: &[
                "CREATE TABLE u (a INT, CONSTRAINT u_fk FOREIGN KEY (a) REFERENCES p (a) RELY)",
            ],
            expected_statements: &[],
            expected_refusal: "relies on or enforces",
        },
        EffectTestCase {
            description: "a foreign key column of another type than its key column is refused",
            setup: &[KEYED],
            statements: &["CREATE TABLE u (a BIGINT REFERENCES p (a))"],
            expected_statements: &[],
            expected_refusal: "of another type",
        },
        EffectTestCase {
            description: "after a foreign key, dropping the table it references is refused",
            setup: &[KEYED, "CREATE TABLE u (a INT, b STRING)"],
            statements: &[
                "ALTER TABLE u ADD FOREIGN KEY (a) REFERENCES p (a) ENABLE NOVALIDATE",
                "INSERT INTO u VALUES (9, 'orphan')",
                "DROP TABLE p",
            ],
            expected_statements: &[],
            expected_refusal: "after an informational foreign key",
        },
        EffectTestCase {
            description: "ADD FOREIGN KEY ENABLE NOVALIDATE changes nothing, and an orphan row inserts",
            setup: &[KEYED, "CREATE TABLE u (a INT, b STRING)"],
            statements: &[
                "ALTER TABLE u ADD FOREIGN KEY (a) REFERENCES p (a) ENABLE NOVALIDATE",
                "INSERT INTO u VALUES (9, 'orphan')",
            ],
            expected_statements: &["CHECKPOINT", "INSERT INTO \"u\" VALUES (9, 'orphan')"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a column's own PRIMARY KEY without a name is refused, as Databricks names it",
            setup: &[],
            statements: &["CREATE TABLE u (a INT NOT NULL PRIMARY KEY)"],
            expected_statements: &[],
            expected_refusal: "without a name",
        },
        EffectTestCase {
            description: "a column's own PRIMARY KEY beside a table PRIMARY KEY is refused",
            setup: &[],
            statements: &[
                "CREATE TABLE u (a INT NOT NULL CONSTRAINT k1 PRIMARY KEY, b INT NOT NULL, CONSTRAINT k2 PRIMARY KEY (b))",
            ],
            expected_statements: &[],
            expected_refusal: "one primary key",
        },
        EffectTestCase {
            description: "a column's own named PRIMARY KEY is held, so ADD CONSTRAINT of a second is refused",
            setup: &[],
            statements: &[
                "CREATE TABLE u (a INT NOT NULL CONSTRAINT u_pk PRIMARY KEY, b INT NOT NULL)",
                "ALTER TABLE u ADD CONSTRAINT u_pk2 PRIMARY KEY (b)",
            ],
            expected_statements: &[],
            expected_refusal: "has a primary key",
        },
        EffectTestCase {
            description: "OPTIONS of the case's own key changes nothing DuckDB stores",
            setup: &[],
            statements: &["CREATE TABLE u (a INT) USING DELTA OPTIONS ('sqb.note' = 'kept')"],
            expected_statements: &["CREATE TABLE \"u\" (\"a\" INTEGER)"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "OPTIONS of a data source key is refused",
            setup: &[],
            statements: &["CREATE TABLE u (a INT) USING DELTA OPTIONS ('path' = 'x')"],
            expected_statements: &[],
            expected_refusal: "data source option `path`",
        },
        EffectTestCase {
            description: "ANALYZE TABLES NOSCAN and IN a schema the case created change nothing",
            setup: &["CREATE SCHEMA s1"],
            statements: &[
                "ANALYZE TABLES COMPUTE STATISTICS NOSCAN",
                "ANALYZE TABLES IN s1 COMPUTE STATISTICS",
            ],
            expected_statements: &["CHECKPOINT", "CHECKPOINT"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "ANALYZE TABLES of a schema the case did not create is refused",
            setup: &[],
            statements: &["ANALYZE TABLES IN s9 COMPUTE STATISTICS"],
            expected_statements: &[],
            expected_refusal: "a schema this script does not create",
        },
        EffectTestCase {
            description: "CACHE SELECT of a table's columns changes nothing",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["CACHE SELECT a, b FROM t WHERE a > 0"],
            expected_statements: &["CHECKPOINT"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "CACHE SELECT of a column the table lacks is refused",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["CACHE SELECT a FROM t WHERE c > 0"],
            expected_statements: &[],
            expected_refusal: "c",
        },
        EffectTestCase {
            description: "CLEAR CACHE raises as a SQL warehouse rejects it",
            setup: &[],
            statements: &["CLEAR CACHE"],
            expected_statements: &[
                "SELECT error('statement unsupported: CLEAR CACHE runs on no SQL warehouse')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "REPAIR TABLE raises for a Delta table",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["MSCK REPAIR TABLE t"],
            expected_statements: &[
                "SELECT error('statement unsupported: REPAIR TABLE of the Delta table `t`')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DROP BLOOMFILTER INDEX drops a DuckDB index no conversion creates, by the column's lower-case name",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["DROP BLOOMFILTER INDEX ON TABLE t FOR COLUMNS (A)"],
            expected_statements: &["DROP INDEX \"sqlbabel_bloomfilter_a\""],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DROP BLOOMFILTER INDEX of a column the table lacks is refused",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["DROP BLOOMFILTER INDEX ON TABLE t FOR COLUMNS (z)"],
            expected_statements: &[],
            expected_refusal: "`z` is no column",
        },
        EffectTestCase {
            description: "BEGIN ATOMIC writing only tables outside the catalog raises before writing",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["BEGIN ATOMIC INSERT INTO t VALUES (3, 'z'); UPDATE t SET a = 1; END"],
            expected_statements: &[
                "SELECT error('statement unsupported: BEGIN ATOMIC writing `t`, which does not commit through the catalog')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "BEGIN ATOMIC writing catalog-managed tables runs as one transaction",
            setup: &[MANAGED],
            statements: &[
                "BEGIN ATOMIC INSERT INTO m VALUES (3, 'z'); DELETE FROM m WHERE a = 1; END",
            ],
            expected_statements: &[
                "BEGIN TRANSACTION; INSERT INTO \"m\" VALUES (3, 'z'); DELETE FROM \"m\" WHERE (\"a\" = 1); COMMIT",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "BEGIN ATOMIC writing a managed table and one outside the catalog is refused",
            setup: &[MANAGED, "CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "BEGIN ATOMIC INSERT INTO m VALUES (3, 'z'); INSERT INTO t VALUES (3, 'z'); END",
            ],
            expected_statements: &[],
            expected_refusal: "one that does not",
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
        let written = converted.map_or_else(|_| Vec::new(), |converted| converted.statements);
        assert_eq!(
            (written, reason.contains(test_case.expected_refusal)),
            (
                test_case
                    .expected_statements
                    .iter()
                    .map(|sql| (*sql).to_owned())
                    .collect::<Vec<String>>(),
                true,
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_a_case_recording_returned_rows_when_converted_then_each_statement_returns_what_databricks_returns()
 {
    let test_cases = [
        EffectTestCase {
            description: "a schema statement returns an empty Result",
            setup: &[],
            statements: &["CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE"],
            expected_statements: &[
                "CREATE SCHEMA \"s1\"; SELECT CAST(NULL AS VARCHAR) AS \"Result\" WHERE false",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "an INSERT of VALUES returns the rows it writes as affected and inserted",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["INSERT INTO t VALUES (1, 'x'), (2, 'y')"],
            expected_statements: &[
                "SET VARIABLE sqlbabel_inserted_rows = 2; INSERT INTO \"t\" VALUES (1, 'x'), (2, 'y'); SELECT CAST(getvariable('sqlbabel_inserted_rows') AS BIGINT) AS \"num_affected_rows\", CAST(getvariable('sqlbabel_inserted_rows') AS BIGINT) AS \"num_inserted_rows\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "an INSERT of a query counts the query's rows before it writes them",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["INSERT INTO t SELECT a, b FROM t"],
            expected_statements: &[
                "SET VARIABLE sqlbabel_inserted_rows = (SELECT count(*) FROM (SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"t\")); INSERT INTO \"t\" SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"t\"; SELECT CAST(getvariable('sqlbabel_inserted_rows') AS BIGINT) AS \"num_affected_rows\", CAST(getvariable('sqlbabel_inserted_rows') AS BIGINT) AS \"num_inserted_rows\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a SET of a query tag, and SET QUERY_TAGS, return the session's one tag",
            setup: &[],
            statements: &["SET QUERY_TAGS['k'] = 'v'", "SET QUERY_TAGS"],
            expected_statements: &[
                "SELECT 'k' AS \"key\", 'v' AS \"value\"",
                "SELECT 'k' AS \"key\", 'v' AS \"value\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "SET QUERY_TAGS of more than one tag, whose order no recording shows, is refused",
            setup: &["SET QUERY_TAGS['a'] = 'x'", "SET QUERY_TAGS['b'] = 'y'"],
            statements: &["SET QUERY_TAGS"],
            expected_statements: &[],
            expected_refusal: "in which order Databricks lists more than one query tag",
        },
        EffectTestCase {
            description: "a CREATE TABLE AS, whose returned rows no receipt shows, is refused",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["CREATE TABLE u AS SELECT * FROM t"],
            expected_statements: &[],
            expected_refusal: "no rule returns the rows Databricks returns for a create_table statement",
        },
        EffectTestCase {
            description: "a CREATE TABLE LIKE, whose returned rows no receipt shows, is refused",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["CREATE TABLE u LIKE t"],
            expected_statements: &[],
            expected_refusal: "no rule returns the rows Databricks returns for a create_table statement",
        },
        EffectTestCase {
            description: "an UPDATE, whose returned rows no receipt shows, is refused",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["UPDATE t SET a = 1"],
            expected_statements: &[],
            expected_refusal: "no rule returns the rows Databricks returns for a update statement",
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
        let converted = analyze_effect((&setup, &statements), &[], true);
        let reason = converted
            .as_ref()
            .map_or_else(|refusal| refusal.reason.clone(), |_| String::new());
        assert_eq!(
            (
                converted.map_or_else(|_| Vec::new(), |converted| converted.statements),
                reason.contains(test_case.expected_refusal),
            ),
            (
                test_case
                    .expected_statements
                    .iter()
                    .map(|sql| (*sql).to_owned())
                    .collect::<Vec<String>>(),
                true,
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_a_zone_the_script_sets_when_converted_then_only_the_recorded_time_reads_convert() {
    let test_cases = [
        ZoneTestCase {
            description: "FROM_UNIXTIME stored after the script sets a zone converts",
            setup: &["CREATE TABLE log (z STRING)"],
            statements: &[
                "SET TIME ZONE 'Asia/Kolkata'",
                "INSERT INTO log SELECT from_unixtime(0) AS z",
            ],
            expected_refusal: None,
        },
        ZoneTestCase {
            description: "the hour of an instant converts",
            setup: &["CREATE TABLE log (n INT)"],
            statements: &[
                "SET TIME ZONE 'Asia/Kolkata'",
                "INSERT INTO log SELECT hour(timestamp_seconds(0)) AS n",
            ],
            expected_refusal: None,
        },
        ZoneTestCase {
            description: "the date of an instant as text converts",
            setup: &["CREATE TABLE log (d STRING)"],
            statements: &[
                "SET TIME ZONE 'Asia/Kolkata'",
                "INSERT INTO log SELECT CAST(to_date(timestamp_seconds(-3600)) AS STRING) AS d",
            ],
            expected_refusal: None,
        },
        ZoneTestCase {
            description: "a zone set in the setup holds, and the read converts",
            setup: &[
                "CREATE TABLE log (z STRING)",
                "SET TIME ZONE 'Asia/Kolkata'",
            ],
            statements: &["INSERT INTO log SELECT from_unixtime(0) AS z"],
            expected_refusal: None,
        },
        ZoneTestCase {
            description: "function-style TIMESTAMP of a number and of a DATE literal converts",
            setup: &["CREATE TABLE flags (b BOOLEAN)"],
            statements: &[
                "SET TIME ZONE 'Asia/Kolkata'",
                "INSERT INTO flags SELECT timestamp(0) = timestamp(DATE '1970-01-01') AS b",
            ],
            expected_refusal: None,
        },
        ZoneTestCase {
            description: "TIMESTAMP of a DATE literal stays refused where the zone repeats midnight",
            setup: &["CREATE TABLE flags (b BOOLEAN)"],
            statements: &[
                "SET TIME ZONE 'America/Havana'",
                "INSERT INTO flags SELECT timestamp(DATE '2026-11-01') = timestamp(1793505600) AS b",
            ],
            expected_refusal: Some(SCRIPT_ZONE),
        },
        ZoneTestCase {
            description: "TIMESTAMP of numbers converts where the zone repeats midnight",
            setup: &["CREATE TABLE flags (b BOOLEAN)"],
            statements: &[
                "SET TIME ZONE 'America/Havana'",
                "INSERT INTO flags SELECT timestamp(1793505600) = timestamp(1793505600) AS b",
            ],
            expected_refusal: None,
        },
        ZoneTestCase {
            description: "a column default reading FROM_UNIXTIME converts",
            setup: &[
                "CREATE TABLE log (id INT, z STRING DEFAULT from_unixtime(0)) TBLPROPERTIES ('delta.feature.allowColumnDefaults' = 'supported')",
            ],
            statements: &[
                "SET TIME ZONE 'Asia/Kolkata'",
                "INSERT INTO log (id) VALUES (1)",
            ],
            expected_refusal: None,
        },
        ZoneTestCase {
            description: "a variable reset to a default reading FROM_UNIXTIME converts",
            setup: &[
                "CREATE TABLE log (z STRING)",
                "DECLARE VARIABLE v STRING DEFAULT from_unixtime(0)",
            ],
            statements: &[
                "SET TIME ZONE 'Asia/Kolkata'",
                "SET VAR v = DEFAULT",
                "INSERT INTO log SELECT v AS z",
            ],
            expected_refusal: None,
        },
        ZoneTestCase {
            description: "a variable set from FROM_UNIXTIME in New York converts",
            setup: &[
                "CREATE TABLE log (z STRING)",
                "DECLARE VARIABLE v STRING",
                "SET TIME ZONE 'America/New_York'",
            ],
            statements: &[
                "SET VAR v = from_unixtime(0)",
                "INSERT INTO log SELECT v AS z",
            ],
            expected_refusal: None,
        },
        ZoneTestCase {
            description: "another time read, DATE_FORMAT, stays refused",
            setup: &["CREATE TABLE log (z STRING)"],
            statements: &[
                "SET TIME ZONE 'Asia/Kolkata'",
                "INSERT INTO log SELECT date_format(timestamp_seconds(0), 'HH') AS z",
            ],
            expected_refusal: Some(SCRIPT_ZONE),
        },
        ZoneTestCase {
            description: "TIMESTAMP_SECONDS read outside HOUR and TO_DATE stays refused",
            setup: &["CREATE TABLE flags (b BOOLEAN)"],
            statements: &[
                "SET TIME ZONE 'Asia/Kolkata'",
                "INSERT INTO flags SELECT timestamp_seconds(0) = timestamp(DATE '1970-01-01') AS b",
            ],
            expected_refusal: Some(SCRIPT_ZONE),
        },
        ZoneTestCase {
            description: "HOUR of an instant read from rows stays refused",
            setup: &["CREATE TABLE log (n INT)", "CREATE TABLE src (s BIGINT)"],
            statements: &[
                "SET TIME ZONE 'Asia/Kolkata'",
                "INSERT INTO log SELECT hour(timestamp_seconds(s)) AS n FROM src",
            ],
            expected_refusal: Some(SCRIPT_ZONE),
        },
        ZoneTestCase {
            description: "TIMESTAMP of a number outside a comparison stays refused",
            setup: &["CREATE TABLE log (n INT)"],
            statements: &[
                "SET TIME ZONE 'Asia/Kolkata'",
                "INSERT INTO log SELECT hour(timestamp(0)) AS n",
            ],
            expected_refusal: Some(SCRIPT_ZONE),
        },
        ZoneTestCase {
            description: "TIMESTAMP of a number compared with == converts",
            setup: &["CREATE TABLE flags (b BOOLEAN)"],
            statements: &[
                "SET TIME ZONE 'Asia/Kolkata'",
                "INSERT INTO flags SELECT timestamp(0) == timestamp(DATE '1970-01-01') AS b",
            ],
            expected_refusal: None,
        },
        ZoneTestCase {
            description: "function-style TIMESTAMP of text stays refused",
            setup: &["CREATE TABLE flags (b BOOLEAN)"],
            statements: &[
                "SET TIME ZONE 'Asia/Kolkata'",
                "INSERT INTO flags SELECT timestamp('1970-01-01') = timestamp(DATE '1970-01-01') AS b",
            ],
            expected_refusal: Some(SCRIPT_ZONE),
        },
        ZoneTestCase {
            description: "a TIMESTAMP literal stays refused",
            setup: &["CREATE TABLE flags (b BOOLEAN)"],
            statements: &[
                "SET TIME ZONE 'Asia/Kolkata'",
                "INSERT INTO flags SELECT TIMESTAMP '1970-01-01 05:30:00' = timestamp(0) AS b",
            ],
            expected_refusal: Some(SCRIPT_ZONE),
        },
        ZoneTestCase {
            description: "a column default reading another time function stays refused",
            setup: &[
                "CREATE TABLE log (id INT, z STRING DEFAULT date_format(timestamp_seconds(0), 'HH')) TBLPROPERTIES ('delta.feature.allowColumnDefaults' = 'supported')",
            ],
            statements: &[
                "SET TIME ZONE 'Asia/Kolkata'",
                "INSERT INTO log (id) VALUES (1)",
            ],
            expected_refusal: Some(SCRIPT_ZONE),
        },
        ZoneTestCase {
            description: "ICU's placeholder zone, which DuckDB reads as UTC, is refused",
            setup: &["CREATE TABLE log (z STRING)"],
            statements: &[
                "SET TIME ZONE 'Etc/Unknown'",
                "INSERT INTO log SELECT from_unixtime(0) AS z",
            ],
            expected_refusal: Some("no zone Databricks knows"),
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
        let reason = analyze_effect((&setup, &statements), &[], false)
            .err()
            .map(|refusal| refusal.reason);
        assert_eq!(
            reason.as_deref().map(|reason| test_case
                .expected_refusal
                .is_some_and(|expected| reason.contains(expected))),
            test_case.expected_refusal.map(|_| true),
            "{}: {reason:?}",
            test_case.description
        );
    }
}

#[test]
fn given_effect_probes_when_converted_then_each_reads_what_the_databricks_probe_reads() {
    let test_cases = [
        ProbeTestCase {
            description: "a table's rows, sorted by every column",
            catalogue: None,
            table: Some("t"),
            names: &[],
            statements: &[],
            expected_setup: "",
            expected_probe: "SELECT * FROM \"t\" ORDER BY ALL",
        },
        ProbeTestCase {
            description: "the session time zone, named as the Databricks probe names it",
            catalogue: Some("session"),
            table: None,
            names: &["timezone"],
            statements: &[],
            expected_setup: "SET TimeZone = 'Etc/UTC'",
            expected_probe: "SELECT 'timezone' AS name, current_setting('TimeZone') AS value",
        },
        ProbeTestCase {
            description: "a probe kind the Databricks profile does not read is refused",
            catalogue: Some("sequences"),
            table: None,
            names: &[],
            statements: &[],
            expected_setup: "",
            expected_probe: "",
        },
        ProbeTestCase {
            description: "a table named with a schema is refused",
            catalogue: None,
            table: Some("s.t"),
            names: &[],
            statements: &[],
            expected_setup: "",
            expected_probe: "",
        },
        ProbeTestCase {
            description: "the tables probe reads the session's catalog alone, leaving out a temporary table as Databricks does",
            catalogue: Some("tables"),
            table: None,
            names: &[],
            statements: &["CREATE TEMPORARY TABLE u (a INT)"],
            expected_setup: "",
            expected_probe: "SELECT CASE table_type WHEN 'VIEW' THEN 'view' ELSE 'table' END AS kind, table_name AS name, TABLE_COMMENT AS comment FROM information_schema.tables WHERE table_catalog = current_database() AND table_schema = current_schema() ORDER BY 1, 2",
        },
        ProbeTestCase {
            description: "after USE moved the session, a table's rows are read from the case's schema by name",
            catalogue: None,
            table: Some("t"),
            names: &[],
            statements: &["CREATE SCHEMA s1", "USE s1"],
            expected_setup: "",
            expected_probe: "SELECT * FROM \"memory\".\"main\".\"t\" ORDER BY ALL",
        },
        ProbeTestCase {
            description: "after USE moved the session, the tables probe reads the case's schema by name",
            catalogue: Some("tables"),
            table: None,
            names: &[],
            statements: &["CREATE SCHEMA s1", "USE s1"],
            expected_setup: "",
            expected_probe: "SELECT CASE table_type WHEN 'VIEW' THEN 'view' ELSE 'table' END AS kind, table_name AS name, TABLE_COMMENT AS comment FROM information_schema.tables WHERE table_catalog = 'memory' AND table_schema = 'main' ORDER BY 1, 2",
        },
        ProbeTestCase {
            description: "a temporary table's rows are read as any table's",
            catalogue: None,
            table: Some("u"),
            names: &[],
            statements: &["CREATE TEMPORARY TABLE u (a INT)"],
            expected_setup: "",
            expected_probe: "SELECT * FROM \"u\" ORDER BY ALL",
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

#[test]
fn given_a_statement_refused_whole_when_converted_then_its_refusal_names_its_own_statement_key() {
    let test_cases = [
        EffectConstructTestCase {
            description: "a SET of a setting that is a form of its own names that setting's key",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET ANSI_MODE = FALSE",
                "INSERT INTO t SELECT CAST('q' AS INT), 'cast'",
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
            description: "a query tag set to a value Databricks may reject names the tag setting's key",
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
            description: "a bare SET lists the settings",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["SET"],
            expected_key: "syntax:stmt_set_list",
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
            description: "CREATE DATABASE names its own key, not CREATE SCHEMA",
            setup: &[],
            statements: &["CREATE DATABASE default"],
            expected_key: "syntax:stmt_create_database",
        },
        EffectConstructTestCase {
            description: "ALTER TABLE ... RECOVER PARTITIONS names its own key",
            setup: &["CREATE TABLE p (a INT, b INT) PARTITIONED BY (b)"],
            statements: &["ALTER TABLE p RECOVER PARTITIONS"],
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
            description: "an INSERT into a partition spec names the partition spec, not the INSERT",
            setup: &["CREATE TABLE p (a INT, b INT) PARTITIONED BY (b)"],
            statements: &["INSERT INTO p PARTITION (b = 3) VALUES (7)"],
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
            description: "REFRESH FUNCTION names its own key",
            setup: &["CREATE FUNCTION f(a INT) RETURNS INT RETURN a + 1"],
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
                || links.contains(&format!("constructs = [\"{}\"]", test_case.expected_key)),
            "{}: no form link names {}, so the refusal would name no form",
            test_case.description,
            test_case.expected_key
        );
    }
}
