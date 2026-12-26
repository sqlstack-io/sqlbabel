//! Bind closed writes to their declared tables and key domains.

use crate::duckdb::analysis::main::analyze_catalogue_effect::analyze_catalogue_effect;
use crate::duckdb::analysis::main::analyze_databricks_comments::analyze_databricks_comments;
use crate::duckdb::analysis::main::analyze_databricks_copy_schema::analyze_databricks_copy_schema;
use crate::duckdb::analysis::main::analyze_databricks_effect::analyze_databricks_effect;
use crate::duckdb::analysis::main::analyze_databricks_returning::analyze_databricks_returning;
use crate::duckdb::conversion::tests::test_types::{
    CatalogueTestCase, EffectTestCase, EnumCollisionTestCase, JoinedMutationTestCase,
    ObservedWriteTestCase, RefuseTestCase, ReturningTestCase, ScriptTestCase,
};

#[test]
fn given_a_private_stage_when_copying_then_require_one_closed_file() {
    let test_cases = [
        CatalogueTestCase {
            description: "copy the complete file to an empty stage",
            statements: &[
                "BEGIN TRANSACTION; INSERT INTO _sqlbabel.stage_backup (path, content) SELECT path, content FROM _sqlbabel.stage_upload; COMMIT",
            ],
            probes: &[("stage_rows", "backup")],
            expected_sql: Some("INSERT INTO `stage_1_backup` SELECT * FROM `stage_1_upload`"),
        },
        CatalogueTestCase {
            description: "a second copy would overwrite the same path",
            statements: &[
                "BEGIN TRANSACTION; INSERT INTO _sqlbabel.stage_backup (path, content) SELECT path, content FROM _sqlbabel.stage_upload; COMMIT",
                "BEGIN TRANSACTION; INSERT INTO _sqlbabel.stage_backup (path, content) SELECT path, content FROM _sqlbabel.stage_upload; COMMIT",
            ],
            probes: &[("stage_rows", "backup")],
            expected_sql: None,
        },
        CatalogueTestCase {
            description: "a different path must not clear the file",
            statements: &[
                "BEGIN TRANSACTION; DELETE FROM _sqlbabel.stage_upload WHERE path = 'other'; COMMIT",
            ],
            probes: &[("stage_rows", "upload")],
            expected_sql: None,
        },
        CatalogueTestCase {
            description: "a copy under a new file name moves the same rows",
            statements: &[
                "BEGIN TRANSACTION; INSERT INTO _sqlbabel.stage_backup (path, content) SELECT 'copy.csv', content FROM _sqlbabel.stage_upload; COMMIT",
            ],
            probes: &[("stage_rows", "backup")],
            expected_sql: Some("INSERT INTO `stage_1_backup` SELECT * FROM `stage_1_upload`"),
        },
        CatalogueTestCase {
            description: "a one-line literal file fills an empty stage",
            statements: &[
                "BEGIN TRANSACTION; INSERT INTO _sqlbabel.stage_backup (path, content) VALUES ('part.csv', encode('4,-11' || chr(10))); COMMIT",
            ],
            probes: &[("stage_rows", "backup")],
            expected_sql: Some("INSERT INTO `stage_1_backup` VALUES (4, -11)"),
        },
        CatalogueTestCase {
            description: "a literal file cannot join a stage that holds one",
            statements: &[
                "BEGIN TRANSACTION; INSERT INTO _sqlbabel.stage_upload (path, content) VALUES ('part.csv', encode('4,-11' || chr(10))); COMMIT",
            ],
            probes: &[("stage_rows", "upload")],
            expected_sql: None,
        },
        CatalogueTestCase {
            description: "a directory refresh keeps the rows",
            statements: &[
                "BEGIN TRANSACTION; ALTER TABLE _sqlbabel.stage_upload ADD COLUMN relative_path VARCHAR; UPDATE _sqlbabel.stage_upload SET relative_path = path; COMMIT",
            ],
            probes: &[("stage_rows", "upload")],
            expected_sql: Some(
                "ALTER TABLE `stage_1_upload` SET TBLPROPERTIES ('sqb.refreshed' = 'true')",
            ),
        },
        CatalogueTestCase {
            description: "an unset retention removes the setting",
            statements: &[
                "ALTER TABLE _sqlbabel.stage_upload ADD COLUMN retention_days INTEGER DEFAULT 1",
                "ALTER TABLE _sqlbabel.stage_upload DROP COLUMN retention_days",
            ],
            probes: &[("stage_rows", "upload")],
            expected_sql: Some(
                "ALTER TABLE `stage_1_upload` UNSET TBLPROPERTIES ('sqb.retention_days')",
            ),
        },
        CatalogueTestCase {
            description: "an undropped stage returns under its name",
            statements: &[
                "ALTER TABLE _sqlbabel.stage_upload RENAME TO retained_stage_upload",
                "ALTER TABLE _sqlbabel.retained_stage_upload RENAME TO stage_upload",
            ],
            probes: &[("stage_rows", "upload")],
            expected_sql: Some("ALTER TABLE `retained_1_upload` RENAME TO `stage_1_upload`"),
        },
        CatalogueTestCase {
            description: "a dropped stage cannot be read before undrop",
            statements: &["ALTER TABLE _sqlbabel.stage_upload RENAME TO retained_stage_upload"],
            probes: &[("stage_rows", "upload")],
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let setup = [
            "SELECT error('Stage scripts require a fresh database') WHERE EXISTS (SELECT 1 FROM duckdb_databases() WHERE lower(database_name) = '_sqlbabel') OR EXISTS (SELECT 1 FROM information_schema.tables WHERE upper(table_name) IN ('ITEMS')); CREATE SCHEMA _sqlbabel; CREATE TABLE _sqlbabel.stage_upload (path VARCHAR PRIMARY KEY, content BLOB NOT NULL, written_at TIMESTAMPTZ DEFAULT current_timestamp)",
            r#"CREATE TABLE "ITEMS" ("ID" DECIMAL(38,0), "UNITS" DECIMAL(38,0))"#,
            r#"INSERT INTO "ITEMS" VALUES (9, -7)"#,
            r#"BEGIN TRANSACTION; INSERT INTO _sqlbabel.stage_upload (path, content) SELECT 'rows', encode(string_agg(a::VARCHAR || ',' || b::VARCHAR || chr(10), '')) FROM "ITEMS" AS source(a, b); COMMIT"#,
            "CREATE TABLE _sqlbabel.stage_backup (path VARCHAR PRIMARY KEY, content BLOB NOT NULL, written_at TIMESTAMPTZ DEFAULT current_timestamp)",
        ].map(str::to_owned);
        let statements = test_case
            .statements
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>();
        let program = analyze_catalogue_effect((&setup, &statements), test_case.probes).ok();
        assert_eq!(
            program
                .as_ref()
                .and_then(|p| p.statements.last())
                .map(String::as_str),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_named_file_format_when_loading_then_require_the_delimiter_the_file_was_written_with() {
    let load = |name: &str| {
        let delimiter = format!(
            "(SELECT field_delimiter FROM _sqlbabel.file_formats WHERE file_format_name = '{name}')"
        );
        format!(
            "BEGIN TRANSACTION; INSERT INTO \"ITEMS\" SELECT split_part(line, {delimiter}, 1)::DECIMAL(38,0) AS id, split_part(line, {delimiter}, 2)::DECIMAL(38,0) AS units FROM (SELECT unnest(string_split(rtrim(decode(content), chr(10)), chr(10))) AS line FROM _sqlbabel.stage_inbox); COMMIT"
        )
    };
    let set = |value: &str| {
        format!(
            "BEGIN TRANSACTION; UPDATE _sqlbabel.file_formats SET field_delimiter = '{value}' WHERE file_format_name = 'CSV_IN'; COMMIT"
        )
    };
    let rename = "BEGIN TRANSACTION; UPDATE _sqlbabel.file_formats SET file_format_name = 'BAR_IN' WHERE file_format_name = 'CSV_IN'; COMMIT".to_owned();
    let test_cases = [
        ScriptTestCase {
            description: "the format now splits on the file's delimiter",
            statements: vec![set("|"), load("CSV_IN")],
            expected_sql: Some("INSERT INTO `ITEMS` SELECT `ID`, `UNITS` FROM `stage_1_inbox`"),
        },
        ScriptTestCase {
            description: "the format still splits on a comma the file does not use",
            statements: vec![load("CSV_IN")],
            expected_sql: None,
        },
        ScriptTestCase {
            description: "a renamed format is loaded by its new name",
            statements: vec![set("|"), rename.clone(), load("BAR_IN")],
            expected_sql: Some("INSERT INTO `ITEMS` SELECT `ID`, `UNITS` FROM `stage_1_inbox`"),
        },
        ScriptTestCase {
            description: "a renamed format no longer answers to its old name",
            statements: vec![set("|"), rename, load("CSV_IN")],
            expected_sql: None,
        },
        ScriptTestCase {
            description: "a changed delimiter is written to the private format",
            statements: vec![set("|")],
            expected_sql: Some(
                "UPDATE `_file_formats_1` SET delimiter = '|' WHERE name = 'CSV_IN'",
            ),
        },
    ];
    for test_case in test_cases {
        let setup = [
            "SELECT error('Stage scripts require a fresh database') WHERE EXISTS (SELECT 1 FROM duckdb_databases() WHERE lower(database_name) = '_sqlbabel') OR EXISTS (SELECT 1 FROM information_schema.tables WHERE upper(table_name) IN ('ITEMS', 'ORDERS')); CREATE SCHEMA _sqlbabel; CREATE TABLE _sqlbabel.file_formats (file_format_name VARCHAR PRIMARY KEY, file_format_type VARCHAR, field_delimiter VARCHAR, skip_header DECIMAL(38,0), comment VARCHAR); CREATE TABLE \"ORDERS\" (\"ID\" DECIMAL(38,0), \"UNITS\" DECIMAL(38,0))",
            "INSERT INTO \"ORDERS\" VALUES (7, -3)",
            "CREATE TABLE \"ITEMS\" (\"ID\" DECIMAL(38,0), \"UNITS\" DECIMAL(38,0))",
            "CREATE TABLE _sqlbabel.stage_inbox (path VARCHAR PRIMARY KEY, content BLOB NOT NULL, written_at TIMESTAMPTZ DEFAULT current_timestamp)",
            "BEGIN TRANSACTION; INSERT INTO _sqlbabel.file_formats VALUES ('CSV_IN', 'CSV', ',', 0, NULL); COMMIT",
            "BEGIN TRANSACTION; INSERT INTO _sqlbabel.stage_inbox (path, content) SELECT 'rows', encode(string_agg(a::VARCHAR || '|' || b::VARCHAR || chr(10), '')) FROM \"ORDERS\" AS source(a, b); COMMIT",
        ]
        .map(str::to_owned);
        let program = analyze_catalogue_effect(
            (&setup, &test_case.statements),
            &[("file_formats", "csv_in,bar_in"), ("table", "items")],
        )
        .ok();
        assert_eq!(
            program
                .as_ref()
                .and_then(|p| p.statements.last())
                .map(String::as_str),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_declared_primary_keys_when_converting_then_declare_them_on_columns_that_never_hold_null() {
    let keyed = "BEGIN TRANSACTION; CREATE TABLE \"ORDERS\" (\"ID\" DECIMAL(38,0), \"UNITS\" DECIMAL(38,0)); INSERT INTO _sqlbabel.declared_keys VALUES ('ORDERS', 'ORDERS_KEY', 'ID', 'PRIMARY KEY', 'NO'); COMMIT";
    let add = |column: &str, kind: &str| {
        format!(
            "BEGIN TRANSACTION; INSERT INTO _sqlbabel.declared_keys VALUES ('ARCHIVED', 'ORDERS_KEY', '{column}', '{kind}', 'NO'); COMMIT"
        )
    };
    let test_cases = [
        ScriptTestCase {
            description: "a created table declares its key and NOT NULL",
            statements: vec![keyed.to_owned()],
            expected_sql: Some("CREATE TABLE `ORDERS` (`ID` DECIMAL(38,0) NOT NULL, `UNITS` DECIMAL(38,0), CONSTRAINT `orders_key` PRIMARY KEY (`ID`)) USING DELTA"),
        },
        ScriptTestCase {
            description: "a copy keeps the source's non-null key column",
            statements: vec![keyed.to_owned(), "INSERT INTO \"ORDERS\" SELECT * FROM \"ARCHIVED\"".to_owned()],
            expected_sql: Some("INSERT INTO `ORDERS` SELECT * FROM `ARCHIVED`"),
        },
        ScriptTestCase {
            description: "a key added later is still declared",
            statements: vec![add("ID", "PRIMARY KEY")],
            expected_sql: Some("ALTER TABLE `ARCHIVED` ADD CONSTRAINT `orders_key` PRIMARY KEY (`ID`)"),
        },
        ScriptTestCase {
            description: "a key over a column holding NULL is refused",
            statements: vec![add("UNITS", "PRIMARY KEY")],
            expected_sql: None,
        },
        ScriptTestCase {
            description: "a unique key has no Databricks declaration",
            statements: vec![add("ID", "UNIQUE")],
            expected_sql: None,
        },
        ScriptTestCase {
            description: "dropping keys drops the declared one",
            statements: vec![add("ID", "PRIMARY KEY"), "BEGIN TRANSACTION; DELETE FROM _sqlbabel.declared_keys WHERE table_name = 'ARCHIVED'; COMMIT".to_owned()],
            expected_sql: Some("ALTER TABLE `ARCHIVED` DROP CONSTRAINT `orders_key`"),
        },
        ScriptTestCase {
            description: "a table without a key has none to drop",
            statements: vec!["BEGIN TRANSACTION; DELETE FROM _sqlbabel.declared_keys WHERE table_name = 'ARCHIVED'; COMMIT".to_owned()],
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let setup = [
            "CREATE SCHEMA _sqlbabel; CREATE TABLE _sqlbabel.declared_keys (table_name VARCHAR, constraint_name VARCHAR, column_name VARCHAR, constraint_type VARCHAR, enforced VARCHAR); CREATE TABLE \"ARCHIVED\" (\"ID\" DECIMAL(38,0), \"UNITS\" DECIMAL(38,0))",
            "INSERT INTO \"ARCHIVED\" VALUES (1, NULL)",
            "INSERT INTO \"ARCHIVED\" VALUES (2, 2147483647)",
        ]
        .map(str::to_owned);
        let program = analyze_catalogue_effect(
            (&setup, &test_case.statements),
            &[
                ("constraints", "archived,orders_key"),
                ("table", "archived"),
            ],
        )
        .ok();
        assert_eq!(
            program
                .as_ref()
                .and_then(|p| p.statements.last())
                .map(String::as_str),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_private_inventory_when_writing_then_require_closed_dependencies() {
    let test_cases = [
        CatalogueTestCase {
            description: "a private scalar macro binds to its own calls",
            statements: &[
                r#"CREATE MACRO "EXTRA"(x DECIMAL(38,0)) AS (x + 3)::DECIMAL(38,0)"#,
                r#"INSERT INTO "ITEMS" SELECT 7, "EXTRA"(8)"#,
            ],
            probes: &[("table", "items")],
            expected_sql: Some("INSERT INTO `ITEMS` SELECT 7, `sqb_EXTRA`(8)"),
        },
        CatalogueTestCase {
            description: "a different function name stays unbound",
            statements: &[
                r#"CREATE MACRO "EXTRA"(x DECIMAL(38,0)) AS (x + 3)::DECIMAL(38,0)"#,
                r#"INSERT INTO "ITEMS" SELECT 7, "OTHER"(8)"#,
            ],
            probes: &[("table", "items")],
            expected_sql: None,
        },
        CatalogueTestCase {
            description: "the unconsumed sequence starts at its first value",
            statements: &[r#"CREATE SEQUENCE "IDS" START 7 INCREMENT 3"#],
            probes: &[("sequences", "ids,other"), ("table", "items")],
            expected_sql: Some("INSERT INTO `_sequence_state_1` VALUES ('IDS', '7', '3', NULL)"),
        },
        CatalogueTestCase {
            description: "a sequence cannot be dropped before creation",
            statements: &[r#"DROP SEQUENCE "IDS""#],
            probes: &[("sequences", "ids,other"), ("table", "items")],
            expected_sql: None,
        },
        CatalogueTestCase {
            description: "the original name is restored from the renamed table",
            statements: &[
                r#"ALTER TABLE "ITEMS" RENAME TO "ARCHIVED""#,
                r#"CREATE TABLE "ITEMS" AS SELECT * FROM "ARCHIVED" LIMIT 0"#,
            ],
            probes: &[("tables", ""), ("table", "items")],
            expected_sql: Some("CREATE TABLE `ITEMS` AS SELECT * FROM `ARCHIVED` LIMIT 0"),
        },
        CatalogueTestCase {
            description: "the probe cannot read a missing name after the rename",
            statements: &[r#"ALTER TABLE "ITEMS" RENAME TO "ARCHIVED""#],
            probes: &[("tables", ""), ("table", "items")],
            expected_sql: None,
        },
        CatalogueTestCase {
            description: "a table copy cannot read an external source",
            statements: &[r#"CREATE TABLE "COPY" AS SELECT * FROM "OTHER""#],
            probes: &[("tables", ""), ("table", "items")],
            expected_sql: None,
        },
        CatalogueTestCase {
            description: "a compound transaction cannot become separate renames",
            statements: &[
                r#"BEGIN TRANSACTION; ALTER TABLE "ITEMS" RENAME TO "OLD"; ALTER TABLE "OLD" RENAME TO "ITEMS"; COMMIT"#,
            ],
            probes: &[("tables", ""), ("table", "items")],
            expected_sql: None,
        },
        CatalogueTestCase {
            description: "a swap becomes three renames through a free name",
            statements: &[
                r#"CREATE TABLE "OLD" ("ID" DECIMAL(38,0), "QTY" DECIMAL(38,0))"#,
                r#"BEGIN TRANSACTION; ALTER TABLE "ITEMS" RENAME TO __sqlbabel_swap; ALTER TABLE "OLD" RENAME TO "ITEMS"; ALTER TABLE __sqlbabel_swap RENAME TO "OLD"; COMMIT"#,
            ],
            probes: &[("tables", ""), ("table", "items")],
            expected_sql: Some("ALTER TABLE `sqb_swap` RENAME TO `OLD`"),
        },
        CatalogueTestCase {
            description: "a swap cannot move a table a view reads",
            statements: &[
                r#"CREATE TABLE "OLD" ("ID" DECIMAL(38,0), "QTY" DECIMAL(38,0))"#,
                r#"CREATE VIEW "SEEN" AS SELECT * FROM "OLD""#,
                r#"BEGIN TRANSACTION; ALTER TABLE "ITEMS" RENAME TO __sqlbabel_swap; ALTER TABLE "OLD" RENAME TO "ITEMS"; ALTER TABLE __sqlbabel_swap RENAME TO "OLD"; COMMIT"#,
            ],
            probes: &[("tables", ""), ("table", "items")],
            expected_sql: None,
        },
        CatalogueTestCase {
            description: "an upsert on the first column merges the second",
            statements: &[
                r#"CREATE TABLE "OLD" ("ID" DECIMAL(38,0), "QTY" DECIMAL(38,0))"#,
                r#"MERGE INTO "ITEMS" USING "OLD" ON "ITEMS"."ID" = "OLD"."ID" WHEN MATCHED THEN UPDATE SET "QTY" = "OLD"."QTY" WHEN NOT MATCHED THEN INSERT ("ID", "QTY") VALUES ("OLD"."ID", "OLD"."QTY")"#,
            ],
            probes: &[("tables", ""), ("table", "items")],
            expected_sql: Some(
                "MERGE INTO `ITEMS` USING `OLD` ON `ITEMS`.`ID` = `OLD`.`ID` WHEN MATCHED THEN UPDATE SET `QTY` = `OLD`.`QTY` WHEN NOT MATCHED THEN INSERT (`ID`, `QTY`) VALUES (`OLD`.`ID`, `OLD`.`QTY`)",
            ),
        },
        CatalogueTestCase {
            description: "an upsert on the second column is not the closed form",
            statements: &[
                r#"CREATE TABLE "OLD" ("ID" DECIMAL(38,0), "QTY" DECIMAL(38,0))"#,
                r#"MERGE INTO "ITEMS" USING "OLD" ON "ITEMS"."QTY" = "OLD"."QTY" WHEN MATCHED THEN UPDATE SET "ID" = "OLD"."ID" WHEN NOT MATCHED THEN INSERT ("ID", "QTY") VALUES ("OLD"."ID", "OLD"."QTY")"#,
            ],
            probes: &[("tables", ""), ("table", "items")],
            expected_sql: None,
        },
        CatalogueTestCase {
            description: "an upsert cannot read a source with other columns",
            statements: &[
                r#"CREATE TABLE "OLD" ("ID" DECIMAL(38,0), "UNITS" DECIMAL(38,0))"#,
                r#"MERGE INTO "ITEMS" USING "OLD" ON "ITEMS"."ID" = "OLD"."ID" WHEN MATCHED THEN UPDATE SET "QTY" = "OLD"."QTY" WHEN NOT MATCHED THEN INSERT ("ID", "QTY") VALUES ("OLD"."ID", "OLD"."QTY")"#,
            ],
            probes: &[("tables", ""), ("table", "items")],
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let setup =
            [r#"CREATE TABLE "ITEMS" ("ID" DECIMAL(38,0), "QTY" DECIMAL(38,0))"#.to_owned()];
        let statements = test_case
            .statements
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>();
        let result = analyze_catalogue_effect((&setup, &statements), test_case.probes).ok();
        assert_eq!(
            result
                .as_ref()
                .and_then(|p| p.statements.last())
                .map(String::as_str),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_renamed_table_function_when_writing_then_require_the_same_body() {
    let rename = |create: &str, drop: &str| {
        format!(r#"BEGIN TRANSACTION; {create}; DROP MACRO {drop}; COMMIT"#)
    };
    let body = r#"(x DECIMAL(38,0)) AS TABLE SELECT (x + 5)::DECIMAL(38,0) AS "QTY""#;
    let call = r#"INSERT INTO "ITEMS" SELECT 4, "QTY" FROM "NEXT"(4)"#.to_owned();
    let test_cases = [
        ScriptTestCase {
            description: "the renamed function replaces the original before its calls",
            statements: vec![
                rename(&format!(r#"CREATE MACRO "NEXT"{body}"#), r#"TABLE "CALC""#),
                call.clone(),
            ],
            expected_sql: Some("INSERT INTO `ITEMS` SELECT 4, `QTY` FROM `sqb_NEXT`(4)"),
        },
        ScriptTestCase {
            description: "a rename that changes the body is a new definition",
            statements: vec![
                rename(
                    r#"CREATE MACRO "NEXT"(x DECIMAL(38,0)) AS TABLE SELECT (x + 6)::DECIMAL(38,0) AS "QTY""#,
                    r#"TABLE "CALC""#,
                ),
                call.clone(),
            ],
            expected_sql: None,
        },
        ScriptTestCase {
            description: "a rename must drop the original table function",
            statements: vec![
                rename(&format!(r#"CREATE MACRO "NEXT"{body}"#), r#""CALC""#),
                call,
            ],
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let setup = [
            r#"CREATE TABLE "ITEMS" ("ID" DECIMAL(38,0), "QTY" DECIMAL(38,0))"#.to_owned(),
            format!(r#"CREATE MACRO "CALC"{body}"#),
        ];
        let result =
            analyze_catalogue_effect((&setup, &test_case.statements), &[("table", "items")]).ok();
        assert_eq!(
            result
                .as_ref()
                .and_then(|p| p.statements.last())
                .map(String::as_str),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_view_comment_when_the_view_or_comment_is_ambiguous_then_refuse() {
    let test_cases = [
        RefuseTestCase {
            description: "the view reads an undeclared table",
            query: "CREATE VIEW counts AS SELECT * FROM other_items",
            expected_reason: "expected a fresh view of the declared table",
        },
        RefuseTestCase {
            description: "an empty remark is indistinguishable from a cleared comment",
            query: "CREATE VIEW counts AS SELECT * FROM items",
            expected_reason: "expected a nonempty plain literal comment",
        },
    ];
    for test_case in test_cases {
        let setup = [
            "CREATE TABLE items (qty INTEGER)".to_owned(),
            "INSERT INTO items VALUES (1)".to_owned(),
            test_case.query.to_owned(),
        ];
        let statements = ["COMMENT ON VIEW counts IS ''".to_owned()];
        let result = analyze_catalogue_effect(
            (&setup, &statements),
            &[("table", "items"), ("comments", "counts")],
        );
        assert_eq!(
            result.err().map(|refusal| refusal.reason).as_deref(),
            Some(test_case.expected_reason),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_enum_update_when_the_lookup_shadows_the_table_then_refuse() {
    let test_cases = [
        EnumCollisionTestCase {
            description: "the generated view would replace the update target",
            table: "sqb_shade",
            expected_reason: "enum lookup view conflicts with the setup table",
        },
        EnumCollisionTestCase {
            description: "relation names are case insensitive",
            table: "SQB_SHADE",
            expected_reason: "enum lookup view conflicts with the setup table",
        },
    ];
    for test_case in test_cases {
        let table = test_case.table;
        let setup = [
            format!("CREATE TABLE {table} (qty INTEGER, label VARCHAR)"),
            format!("INSERT INTO {table} VALUES (2, 'green')"),
        ];
        let statements = [
            "CREATE TYPE shade AS ENUM ('green', 'blue')".to_owned(),
            format!("UPDATE {table} SET qty = qty + 1 WHERE label::shade < 'blue'::shade"),
        ];
        let result = analyze_databricks_effect((&setup, &statements), &[table.to_owned()]);
        assert_eq!(
            result.err().map(|refusal| refusal.reason).as_deref(),
            Some(test_case.expected_reason),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_enum_update_when_binding_labels_then_require_known_values() {
    let test_cases = [
        JoinedMutationTestCase {
            description: "declaration order rather than lexical order, with duplicates and nulls",
            rows: "(2, 'red'), (5, 'red'), (7, NULL)",
            statement: "UPDATE items SET qty = qty + 1 WHERE label::shade < 'blue'::shade",
            expected_sql: Ok(
                "CREATE VIEW `sqb_shade` AS SELECT 'red' AS `enum_label`, 0 AS `enum_rank` UNION ALL SELECT 'blue' AS `enum_label`, 1 AS `enum_rank`; MERGE INTO `items` AS `t` USING `sqb_shade` AS `e` ON `t`.`label` = `e`.`enum_label` WHEN MATCHED AND `e`.`enum_rank` < 1 THEN UPDATE SET `qty` = `t`.`qty` + CAST('1' AS INT)",
            ),
        },
        JoinedMutationTestCase {
            description: "a missing label would silently skip an invalid cast",
            rows: "(2, 'red'), (5, 'Red')",
            statement: "UPDATE items SET qty = qty + 1 WHERE label::shade < 'blue'::shade",
            expected_sql: Err("every non-null input must be a declared enum label"),
        },
        JoinedMutationTestCase {
            description: "the bound must belong to the declared enum",
            rows: "(2, 'red')",
            statement: "UPDATE items SET qty = qty + 1 WHERE label::shade < 'pink'::shade",
            expected_sql: Err("unknown enum bound"),
        },
    ];
    for test_case in test_cases {
        let setup = [
            "CREATE TABLE items (qty INTEGER, label VARCHAR)".to_owned(),
            format!("INSERT INTO items VALUES {}", test_case.rows),
        ];
        let statements = [
            "CREATE TYPE shade AS ENUM ('red', 'blue')".to_owned(),
            test_case.statement.to_owned(),
        ];
        let result = analyze_databricks_effect((&setup, &statements), &["items".to_owned()])
            .map(|converted| converted.statements.join("; "))
            .map_err(|refusal| refusal.reason);
        assert_eq!(
            result.as_deref().map_err(String::as_str),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_optimizer_commands_when_converting_then_preserve_scope_with_a_notice() {
    let setup = ["CREATE TABLE items (qty INT, code INT)".to_owned()];
    let test_cases = [
        ReturningTestCase {
            description: "the only table in the database",
            statement: "ANALYZE",
            expected_sql: Some("ANALYZE TABLE `items` COMPUTE STATISTICS FOR ALL COLUMNS"),
        },
        ReturningTestCase {
            description: "column statistics never delete old data files",
            statement: "VACUUM ANALYZE items(code)",
            expected_sql: Some("ANALYZE TABLE `items` COMPUTE STATISTICS FOR COLUMNS `code`"),
        },
        ReturningTestCase {
            description: "the requested column must exist",
            statement: "VACUUM items(missing)",
            expected_sql: None,
        },
        ReturningTestCase {
            description: "no whole-database storage operations",
            statement: "VACUUM FULL",
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks_effect(
            (&setup, &[test_case.statement.to_owned()]),
            &["items".to_owned()],
        );
        assert_eq!(
            result
                .as_ref()
                .ok()
                .map(|effect| effect.statements.join("; "))
                .as_deref(),
            test_case.expected_sql,
            "{}: {result:?}",
            test_case.description
        );
        assert_eq!(
            result.is_ok_and(|effect| effect
                .provenance
                .divergences
                .contains_key("optimizer_statistics")),
            test_case.expected_sql.is_some(),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_schema_copy_when_binding_then_require_the_complete_inventory() {
    let test_cases = [
        ObservedWriteTestCase {
            description: "one seeded table with mixed nullability",
            setup: &[
                "CREATE TABLE items (id INT NOT NULL, label VARCHAR)",
                "INSERT INTO items VALUES (2, NULL)",
                "ATTACH ':memory:' AS dest",
            ],
            statements: &["COPY FROM DATABASE memory TO dest (SCHEMA)"],
            probe: "dest.items",
            expected_sql: Some(
                "CREATE TABLE `items` (`id` INT NOT NULL, `label` STRING) USING DELTA",
            ),
        },
        ObservedWriteTestCase {
            description: "an extra view would also need copying",
            setup: &[
                "CREATE TABLE items (id INT)",
                "INSERT INTO items VALUES (2)",
                "CREATE VIEW v AS SELECT id FROM items",
                "ATTACH ':memory:' AS dest",
            ],
            statements: &["COPY FROM DATABASE memory TO dest (SCHEMA)"],
            probe: "dest.items",
            expected_sql: None,
        },
        ObservedWriteTestCase {
            description: "do not copy to a different destination",
            setup: &[
                "CREATE TABLE items (id INT)",
                "INSERT INTO items VALUES (2)",
                "ATTACH ':memory:' AS dest",
            ],
            statements: &["COPY FROM DATABASE memory TO other (SCHEMA)"],
            probe: "other.items",
            expected_sql: None,
        },
        ObservedWriteTestCase {
            description: "a data copy cannot leave rows behind",
            setup: &[
                "CREATE TABLE items (id INT)",
                "INSERT INTO items VALUES (2)",
                "ATTACH ':memory:' AS dest",
            ],
            statements: &["COPY FROM DATABASE memory TO dest"],
            probe: "dest.items",
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let setup: Vec<String> = test_case.setup.iter().map(|s| s.to_string()).collect();
        let statements: Vec<String> = test_case.statements.iter().map(|s| s.to_string()).collect();
        let result = analyze_databricks_copy_schema((&setup, &statements), test_case.probe);
        assert_eq!(
            result
                .as_ref()
                .ok()
                .map(|effect| effect.statements.join("; "))
                .as_deref(),
            test_case.expected_sql,
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_returning_writes_when_converting_then_read_only_the_changed_rows() {
    let setup = [
        "CREATE TABLE items (id INT)".to_owned(),
        "INSERT INTO items VALUES (12)".to_owned(),
    ];
    let test_cases = [
        ReturningTestCase {
            description: "all rows",
            statement: "UPDATE items SET id = id + 1 RETURNING id",
            expected_sql: Some(
                "BEGIN ATOMIC UPDATE `items` SET `id` = (`id` + CAST('1' AS INT)); SELECT `id` FROM `items`; END",
            ),
        },
        ReturningTestCase {
            description: "a bare column keeps the bound name",
            statement: "WITH added AS (INSERT INTO items VALUES (7) RETURNING *) SELECT ID FROM added",
            expected_sql: Some(
                "BEGIN ATOMIC INSERT INTO `items` (`id`) VALUES (CAST('7' AS INT)); SELECT `id` FROM VALUES (CAST('7' AS INT)) AS `added`(`id`); END",
            ),
        },
        ReturningTestCase {
            description: "an expression keeps the reference spelling and reads only the inserted row",
            statement: "WITH added AS (INSERT INTO items VALUES (7) RETURNING *) SELECT ID + 2 FROM added",
            expected_sql: Some(
                "BEGIN ATOMIC INSERT INTO `items` (`id`) VALUES (CAST('7' AS INT)); SELECT (`id` + CAST('2' AS INT)) AS `(ID + 2)` FROM VALUES (CAST('7' AS INT)) AS `added`(`id`); END",
            ),
        },
        ReturningTestCase {
            description: "a filter can omit rows",
            statement: "UPDATE items SET id = 7 WHERE id = 12 RETURNING id",
            expected_sql: None,
        },
        ReturningTestCase {
            description: "no projection",
            statement: "UPDATE items SET id = 7",
            expected_sql: None,
        },
        ReturningTestCase {
            description: "unbound projection",
            statement: "UPDATE items SET id = 7 RETURNING missing",
            expected_sql: None,
        },
        ReturningTestCase {
            description: "reading the whole table would include the seed",
            statement: "WITH added AS (INSERT INTO items VALUES (7) RETURNING *) SELECT id FROM items",
            expected_sql: None,
        },
        ReturningTestCase {
            description: "more than one row",
            statement: "WITH added AS (INSERT INTO items VALUES (7), (9) RETURNING *) SELECT id FROM added",
            expected_sql: None,
        },
        ReturningTestCase {
            description: "altered returning value",
            statement: "WITH added AS (INSERT INTO items VALUES (7) RETURNING id + 1) SELECT id FROM added",
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks_returning(
            (&setup, &[test_case.statement.to_owned()]),
            &["items".to_owned()],
        );
        assert_eq!(
            result
                .ok()
                .map(|converted| converted.statements.join("; "))
                .as_deref(),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_named_checks_when_inserting_then_allow_unknown_only_for_nullable_inputs() {
    let test_cases = [
        ObservedWriteTestCase {
            description: "a null value passes the named check",
            setup: &["CREATE TABLE items (qty INT, CONSTRAINT minimum CHECK (qty > 3))"],
            statements: &["INSERT INTO items VALUES (NULL), (4)"],
            probe: "items",
            expected_sql: Some(
                "ALTER TABLE `items` ADD CONSTRAINT `minimum` CHECK (`qty` IS NULL OR `qty` > 3)",
            ),
        },
        ObservedWriteTestCase {
            description: "a second constraint cannot be discarded",
            setup: &[
                "CREATE TABLE items (qty INT, CONSTRAINT minimum CHECK (qty > 3), UNIQUE(qty))",
            ],
            statements: &["INSERT INTO items VALUES (4)"],
            probe: "items",
            expected_sql: None,
        },
        ObservedWriteTestCase {
            description: "an expression can return null for a non-null input",
            setup: &["CREATE TABLE items (qty INT, CONSTRAINT minimum CHECK (NULLIF(qty, 1) > 3))"],
            statements: &["INSERT INTO items VALUES (1)"],
            probe: "items",
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let setup: Vec<String> = test_case.setup.iter().map(|s| s.to_string()).collect();
        let statements: Vec<String> = test_case.statements.iter().map(|s| s.to_string()).collect();
        let result =
            analyze_databricks_effect((&setup, &statements), &[test_case.probe.to_owned()]);
        assert_eq!(
            result.as_ref().ok().map(|effect| effect.setup[1].as_str()),
            test_case.expected_sql,
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_closed_scripts_when_observing_writes_then_bind_the_destination_and_domain() {
    let test_cases = [
        ObservedWriteTestCase {
            description: "a new constraint is installed in the creation step",
            setup: &[
                "CREATE TABLE items (qty INT)",
                "INSERT INTO items VALUES (2)",
            ],
            statements: &[
                "CREATE TABLE fresh (qty INT, CONSTRAINT minimum CHECK (qty > 3))",
                "INSERT INTO fresh VALUES (4)",
            ],
            probe: "fresh",
            expected_sql: Some(
                "BEGIN CREATE TABLE `fresh` (`qty` INT) USING DELTA; ALTER TABLE `fresh` ADD CONSTRAINT `minimum` CHECK (`qty` IS NULL OR `qty` > 3); END; INSERT INTO `fresh` (`qty`) VALUES (CAST('4' AS INT))",
            ),
        },
        ObservedWriteTestCase {
            description: "a schema can contain a table that shadows its source",
            setup: &["CREATE TABLE items (qty INT)"],
            statements: &[
                "CREATE SCHEMA memory.archive",
                "CREATE TABLE archive.items AS SELECT qty FROM items",
                "INSERT INTO items SELECT qty FROM memory.archive.items",
            ],
            probe: "items",
            expected_sql: Some(
                "CREATE SCHEMA `s1`; CREATE TABLE `s1`.`items` USING DELTA AS SELECT `qty` AS `qty` FROM `items`; INSERT INTO `items` (`qty`) SELECT `qty` FROM `s1`.`items`",
            ),
        },
        ObservedWriteTestCase {
            description: "the copied table cannot be read from a different schema",
            setup: &["CREATE TABLE items (qty INT)"],
            statements: &[
                "CREATE SCHEMA archive",
                "CREATE TABLE archive.items AS SELECT qty FROM items",
                "INSERT INTO items SELECT qty FROM other.items",
            ],
            probe: "items",
            expected_sql: None,
        },
        ObservedWriteTestCase {
            description: "the last sequence value exceeds the column range",
            setup: &[
                "CREATE TABLE items (id INTEGER, label VARCHAR)",
                "INSERT INTO items VALUES (1, NULL)",
            ],
            statements: &[
                "CREATE SEQUENCE s START 2147483647",
                "INSERT INTO items VALUES (nextval('s'), 'a')",
                "INSERT INTO items VALUES (nextval('s'), 'b')",
            ],
            probe: "items",
            expected_sql: None,
        },
        ObservedWriteTestCase {
            description: "nextval must reference the private sequence",
            setup: &[
                "CREATE TABLE items (id INTEGER, label VARCHAR)",
                "INSERT INTO items VALUES (1, NULL)",
            ],
            statements: &[
                "CREATE SEQUENCE s START 7",
                "INSERT INTO items VALUES (nextval('other'), 'a')",
            ],
            probe: "items",
            expected_sql: None,
        },
        ObservedWriteTestCase {
            description: "commit terminates a catalog-managed transaction",
            setup: &["CREATE TABLE items (id INTEGER)"],
            statements: &["BEGIN", "DELETE FROM items", "COMMIT"],
            probe: "items",
            expected_sql: Some("BEGIN TRANSACTION; DELETE FROM `items`; COMMIT"),
        },
        ObservedWriteTestCase {
            description: "abort rolls the deletion back",
            setup: &["CREATE TABLE items (id INTEGER)"],
            statements: &["BEGIN", "DELETE FROM items", "ABORT"],
            probe: "items",
            expected_sql: Some("BEGIN TRANSACTION; DELETE FROM `items`; ROLLBACK"),
        },
        ObservedWriteTestCase {
            description: "an added decimal column binds the following write",
            setup: &["CREATE TABLE items (id DECIMAL(38,0))"],
            statements: &[
                "ALTER TABLE items ADD COLUMN qty DECIMAL(38,0)",
                "UPDATE items SET qty = 7 WHERE id = 1",
            ],
            probe: "items",
            expected_sql: Some(
                "ALTER TABLE `items` ADD COLUMNS (`qty` DECIMAL(38,0)); UPDATE `items` SET `qty` = CAST(CAST('7' AS INT) AS DECIMAL(38,0)) WHERE (`id` = CAST('1' AS INT))",
            ),
        },
        ObservedWriteTestCase {
            description: "a second transaction leaves the first commit intact",
            setup: &["CREATE TABLE \"Items\" (qty DECIMAL(38,0))"],
            statements: &[
                "BEGIN",
                "INSERT INTO items VALUES (3000000000)",
                "COMMIT",
                "BEGIN",
                "DELETE FROM \"Items\"",
                "ROLLBACK",
            ],
            probe: "items",
            expected_sql: Some(
                "BEGIN TRANSACTION; INSERT INTO `Items` (`qty`) VALUES (CAST(CAST('3000000000' AS BIGINT) AS DECIMAL(38,0))); COMMIT; BEGIN TRANSACTION; DELETE FROM `Items`; ROLLBACK",
            ),
        },
        ObservedWriteTestCase {
            description: "a quoted name cannot escape the private table",
            setup: &["CREATE TABLE \"Items\" (qty DECIMAL(38,0))"],
            statements: &["DELETE FROM \"other.Items\""],
            probe: "items",
            expected_sql: None,
        },
        ObservedWriteTestCase {
            description: "decimal assignment cannot narrow an integer",
            setup: &["CREATE TABLE items (qty DECIMAL(10,2))"],
            statements: &["INSERT INTO items VALUES (2147483647)"],
            probe: "items",
            expected_sql: None,
        },
        ObservedWriteTestCase {
            description: "a second transaction must also close",
            setup: &["CREATE TABLE items (id INTEGER)"],
            statements: &[
                "BEGIN",
                "DELETE FROM items",
                "COMMIT",
                "BEGIN",
                "DELETE FROM items",
            ],
            probe: "items",
            expected_sql: None,
        },
        ObservedWriteTestCase {
            description: "truncate cannot run inside the transaction",
            setup: &["CREATE TABLE items (id INTEGER)"],
            statements: &["BEGIN", "TRUNCATE items", "COMMIT"],
            probe: "items",
            expected_sql: None,
        },
        ObservedWriteTestCase {
            description: "the script must close the transaction",
            setup: &["CREATE TABLE items (id INTEGER)"],
            statements: &["BEGIN", "DELETE FROM items"],
            probe: "items",
            expected_sql: None,
        },
        ObservedWriteTestCase {
            description: "the second materialization cannot drop the input",
            setup: &["CREATE TABLE t (a INTEGER)"],
            statements: &[
                "CREATE TABLE u AS SELECT * FROM t WHERE a = 1",
                "DROP TABLE t",
                "CREATE TABLE u AS SELECT * FROM t WHERE a = 2",
                "INSERT INTO t SELECT * FROM u",
            ],
            probe: "t",
            expected_sql: None,
        },
        ObservedWriteTestCase {
            description: "only the second projection supplies the appended rows",
            setup: &["CREATE TABLE t (a INTEGER)"],
            statements: &[
                "CREATE TABLE u AS SELECT * FROM t WHERE a = 1",
                "DROP TABLE u",
                "CREATE TABLE u AS SELECT * FROM t WHERE a = 2",
                "INSERT INTO t SELECT * FROM u",
            ],
            probe: "t",
            expected_sql: Some(
                "CREATE TABLE `u` USING DELTA AS SELECT * FROM `t` WHERE (`a` = CAST('1' AS INT)); DROP TABLE `u`; CREATE TABLE `u` USING DELTA AS SELECT * FROM `t` WHERE (`a` = CAST('2' AS INT)); INSERT INTO `t` (`a`) SELECT * FROM `u`",
            ),
        },
        ObservedWriteTestCase {
            description: "a conflict can skip an existing row without updating it",
            setup: &[
                "CREATE TABLE t (a INTEGER PRIMARY KEY, b VARCHAR)",
                "INSERT INTO t VALUES (2, 'y')",
            ],
            statements: &["INSERT INTO t VALUES (2, 'n') ON CONFLICT DO NOTHING"],
            probe: "t",
            expected_sql: Some(
                "MERGE INTO `t` AS `t` USING (SELECT 2 AS `k`, 'n' AS `v`) AS `s` ON `t`.`a` = `s`.`k` WHEN NOT MATCHED THEN INSERT (`a`, `b`) VALUES (`s`.`k`, `s`.`v`)",
            ),
        },
        ObservedWriteTestCase {
            description: "a conflicting write cannot ignore a duplicate in the initial data",
            setup: &[
                "CREATE TABLE t (a INTEGER PRIMARY KEY, b VARCHAR)",
                "INSERT INTO t VALUES (1, 'x'), (1, 'y')",
            ],
            statements: &["INSERT OR REPLACE INTO t VALUES (1, 'n')"],
            probe: "t",
            expected_sql: None,
        },
        ObservedWriteTestCase {
            description: "a keyed write must not replace the entire table",
            setup: &[
                "CREATE TABLE t (a INTEGER PRIMARY KEY, b VARCHAR)",
                "INSERT INTO t VALUES (1, 'x'), (2, 'y')",
            ],
            statements: &["INSERT OR REPLACE INTO t VALUES (2, 'n')"],
            probe: "t",
            expected_sql: Some(
                "MERGE INTO `t` AS `t` USING (SELECT 2 AS `k`, 'n' AS `v`) AS `s` ON `t`.`a` = `s`.`k` WHEN MATCHED THEN UPDATE SET `b` = `s`.`v` WHEN NOT MATCHED THEN INSERT (`a`, `b`) VALUES (`s`.`k`, `s`.`v`)",
            ),
        },
        ObservedWriteTestCase {
            description: "a projection cannot replace an unrelated table",
            setup: &["CREATE TABLE t (a INTEGER, b VARCHAR)"],
            statements: &["CREATE OR REPLACE TABLE other AS SELECT a FROM t WHERE a < 3"],
            probe: "t",
            expected_sql: None,
        },
        ObservedWriteTestCase {
            description: "a removed label cannot silently skip the insert",
            setup: &[
                "CREATE TABLE items (id INTEGER, label VARCHAR)",
                "INSERT INTO items VALUES (1, NULL)",
                "CREATE TYPE shade AS ENUM ('red')",
            ],
            statements: &[
                "CREATE OR REPLACE TYPE shade AS ENUM ('blue')",
                "INSERT INTO items VALUES (4, 'red'::shade::VARCHAR)",
            ],
            probe: "items",
            expected_sql: None,
        },
        ObservedWriteTestCase {
            description: "a derived enum cannot read an unrelated source",
            setup: &[
                "CREATE TABLE items (label VARCHAR)",
                "INSERT INTO items VALUES ('blue'), ('blue'), (NULL)",
                "CREATE TABLE observed (value_text VARCHAR)",
            ],
            statements: &[
                "CREATE TYPE shade AS ENUM (SELECT label FROM other WHERE label IS NOT NULL ORDER BY label)",
                "INSERT INTO observed SELECT unnest(enum_range(NULL::shade))::VARCHAR",
            ],
            probe: "observed",
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let setup = test_case
            .setup
            .iter()
            .copied()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let statements = test_case
            .statements
            .iter()
            .copied()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let result =
            analyze_databricks_effect((&setup, &statements), &[test_case.probe.to_owned()]);
        assert_eq!(
            result
                .as_ref()
                .ok()
                .map(|s| s.statements.join("; "))
                .as_deref(),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_joined_mutations_when_converting_then_require_distinct_source_keys() {
    let test_cases = [
        JoinedMutationTestCase {
            description: "the source key is the second column",
            rows: "('blue', 7), ('blue', 8)",
            statement: "UPDATE items SET label = changes.color FROM changes WHERE items.id = changes.item_id",
            expected_sql: Ok(
                "MERGE INTO `items` USING `changes` ON `items`.`id` = `changes`.`item_id` WHEN MATCHED THEN UPDATE SET `label` = `changes`.`color`",
            ),
        },
        JoinedMutationTestCase {
            description: "a native matched update over distinct source keys converts as it is",
            rows: "('blue', 7), ('green', 8)",
            statement: "MERGE INTO items USING changes ON items.id = changes.item_id WHEN MATCHED THEN UPDATE SET label = changes.color",
            expected_sql: Ok(
                "MERGE INTO `items` USING `changes` ON `items`.`id` = `changes`.`item_id` WHEN MATCHED THEN UPDATE SET `label` = `changes`.`color`",
            ),
        },
        JoinedMutationTestCase {
            description: "a native matched update over a repeated source key, which DuckDB applies twice and Databricks rejects",
            rows: "('blue', 7), ('green', 7)",
            statement: "MERGE INTO items USING changes ON items.id = changes.item_id WHEN MATCHED THEN UPDATE SET label = changes.color",
            expected_sql: Err(
                "a MERGE whose source may match a target row more than once, which DuckDB applies once per match and the target rejects; the case must insert distinct integer keys into the source",
            ),
        },
        JoinedMutationTestCase {
            description: "duplicate keys cannot silently pick a new value",
            rows: "('blue', 7), ('green', 7)",
            statement: "UPDATE items SET label = changes.color FROM changes WHERE items.id = changes.item_id",
            expected_sql: Err("the source key must contain distinct integers"),
        },
        JoinedMutationTestCase {
            description: "an external DELETE source is not the declared fixture",
            rows: "('blue', 7)",
            statement: "DELETE FROM items USING other WHERE items.id = other.item_id",
            expected_sql: Err("expected two distinct fixture tables in the join"),
        },
    ];
    for test_case in test_cases {
        let setup = [
            "CREATE TABLE items (id INTEGER, label VARCHAR)".to_owned(),
            "INSERT INTO items VALUES (7, 'red')".to_owned(),
            "CREATE TABLE changes (color VARCHAR, item_id INTEGER)".to_owned(),
            format!("INSERT INTO changes VALUES {}", test_case.rows),
        ];
        let result = analyze_databricks_effect(
            (&setup, &[test_case.statement.to_owned()]),
            &["items".to_owned()],
        )
        .map(|converted| converted.statements.join("; "))
        .map_err(|refusal| refusal.reason);
        assert_eq!(
            result.as_deref().map_err(String::as_str),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_column_comments_when_observing_then_require_the_declared_column() {
    let test_cases = [
        RefuseTestCase {
            description: "same column on another table",
            query: "COMMENT ON COLUMN other.label IS 'Blue'",
            expected_reason: "local column",
        },
        RefuseTestCase {
            description: "a comment cannot introduce string substitution",
            query: "COMMENT ON COLUMN items.label IS '$name'",
            expected_reason: "literal comment",
        },
    ];
    for test_case in test_cases {
        let setup = ["CREATE TABLE items (label VARCHAR)".to_owned()];
        let result = analyze_databricks_comments((&setup, &[test_case.query.to_owned()]), "items");
        assert!(
            matches!(result, Err(error) if error.reason.contains(test_case.expected_reason)),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_local_table_when_mutating_then_bind_names_and_read_back_the_same_table() {
    let test_cases = [
        EffectTestCase {
            description: "CSV headers do not rename positional COPY fields",
            statements: &[
                "COPY items FROM '/Volumes/data/docs/files/items.csv' (FORMAT CSV, HEADER TRUE)",
            ],
            probes: &["items"],
            expected_statements: &[
                "INSERT INTO `items` SELECT c0, c1 FROM read_files('/Volumes/data/docs/files/items.csv', format => 'csv', schema => 'c0 INT, c1 STRING', header => true, enforceSchema => true, multiLine => true, escape => '\"', mode => 'FAILFAST')",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "legacy CSV options select the same positional reader",
            statements: &[
                "COPY items FROM '/Volumes/data/docs/files/items.csv' WITH DELIMITER ',' CSV HEADER",
            ],
            probes: &["items"],
            expected_statements: &[
                "INSERT INTO `items` SELECT c0, c1 FROM read_files('/Volumes/data/docs/files/items.csv', format => 'csv', schema => 'c0 INT, c1 STRING', header => true, enforceSchema => true, multiLine => true, escape => '\"', mode => 'FAILFAST')",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "a typed integer macro binds its parameter and update input separately",
            statements: &[
                "CREATE MACRO triple(n INTEGER) AS n * 3",
                "UPDATE items SET qty = triple(qty)",
            ],
            probes: &["items"],
            expected_statements: &[
                "CREATE FUNCTION `sqb_triple`(`n` INT) RETURNS INT RETURN (`n` * CAST('3' AS INT))",
                "UPDATE `items` SET `qty` = `sqb_triple`(`qty`)",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "reordered aliases, conditional update and counted truncate",
            statements: &[
                "INSERT INTO items BY NAME SELECT 'blue' AS label, 7 AS qty",
                "UPDATE items SET label = 'green' WHERE qty = 7",
                "TRUNCATE TABLE items",
            ],
            probes: &["items"],
            expected_statements: &[
                "INSERT INTO `items` (`label`, `qty`) VALUES ('blue', CAST('7' AS INT))",
                "UPDATE `items` SET `label` = 'green' WHERE (`qty` = CAST('7' AS INT))",
                "DELETE FROM `items`",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "renaming a view preserves its projected column types",
            statements: &[
                "CREATE VIEW stock AS SELECT qty, label FROM items",
                "ALTER VIEW stock RENAME TO available",
                "INSERT INTO items SELECT qty, label FROM available",
            ],
            probes: &["items"],
            expected_statements: &[
                "CREATE VIEW `stock` AS SELECT `qty` AS `qty`, `label` AS `label` FROM `items`",
                "ALTER VIEW `stock` RENAME TO `available`",
                "INSERT INTO `items` (`qty`, `label`) SELECT `qty`, `label` FROM `available`",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "prepared executions bind by number and insert only their own row",
            statements: &[
                "PREPARE add_item AS INSERT INTO items VALUES ($2, $1)",
                "EXECUTE add_item('blue', 7)",
                "EXECUTE add_item(NULL, 9)",
            ],
            probes: &["items"],
            expected_statements: &[
                "CREATE VIEW `items_prepared` AS SELECT 0 AS `call_id`, CAST('7' AS INT) AS `c0`, 'blue' AS `c1` UNION ALL SELECT 1 AS `call_id`, CAST('9' AS INT) AS `c0`, CAST(NULL AS STRING) AS `c1`",
                "INSERT INTO `items` SELECT `c0`, `c1` FROM `items_prepared` WHERE `call_id` = 0",
                "INSERT INTO `items` SELECT `c0`, `c1` FROM `items_prepared` WHERE `call_id` = 1",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "a reset variable contributes one null, not an empty result",
            statements: &[
                "SET VARIABLE amount = 7",
                "RESET VARIABLE amount",
                "INSERT INTO items VALUES (getvariable('amount'), 'blue')",
            ],
            probes: &["items"],
            expected_statements: &[
                "CREATE VIEW `items_variable` AS SELECT CAST('7' AS INT) AS `value`",
                "ALTER VIEW `items_variable` AS SELECT CAST(NULL AS INT) AS `value`",
                "INSERT INTO `items` SELECT `value`, 'blue' FROM `items_variable`",
            ],
            expected_divergences: &[],
        },
    ];
    let setup = ["CREATE TABLE items (qty INTEGER, label VARCHAR)".to_owned()];
    for test_case in test_cases {
        let statements: Vec<String> = test_case.statements.iter().map(|s| s.to_string()).collect();
        let probes: Vec<String> = test_case.probes.iter().map(|s| s.to_string()).collect();
        let converted =
            analyze_databricks_effect((&setup, &statements), &probes).expect(test_case.description);
        assert_eq!(
            converted.setup,
            ["CREATE TABLE `items` (`qty` INT, `label` STRING) USING DELTA"],
            "{}",
            test_case.description
        );
        assert_eq!(
            converted.statements, test_case.expected_statements,
            "{}",
            test_case.description
        );
        assert_eq!(
            converted.probes,
            ["SELECT * FROM `items`"],
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_widened_column_when_inserting_then_use_the_new_width() {
    let test_cases = [EffectTestCase {
        description: "the inserted value exceeds the original integer width",
        statements: &[
            "ALTER TABLE items ALTER COLUMN qty TYPE BIGINT",
            "INSERT INTO items VALUES (3000000000)",
        ],
        probes: &["items"],
        expected_statements: &[
            "ALTER TABLE `items` ALTER COLUMN `qty` TYPE BIGINT",
            "INSERT INTO `items` (`qty`) VALUES (CAST('3000000000' AS BIGINT))",
        ],
        expected_divergences: &[],
    }];
    let setup = ["CREATE TABLE items (qty INTEGER)".to_owned()];
    for test_case in test_cases {
        let statements: Vec<String> = test_case.statements.iter().map(|s| s.to_string()).collect();
        let probes: Vec<String> = test_case.probes.iter().map(|s| s.to_string()).collect();
        let converted =
            analyze_databricks_effect((&setup, &statements), &probes).expect(test_case.description);
        assert_eq!(
            converted.setup,
            [
                "CREATE TABLE `items` (`qty` INT) USING DELTA TBLPROPERTIES ('delta.enableTypeWidening' = 'true')"
            ],
            "{}",
            test_case.description
        );
        assert_eq!(
            converted.statements, test_case.expected_statements,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_unbound_or_unsupported_mutations_when_converting_then_refuse_the_entire_case() {
    let test_cases = [
        RefuseTestCase {
            description: "a rename must not collide with another column",
            query: "ALTER TABLE items RENAME COLUMN label TO QTY",
            expected_reason: "column already exists",
        },
        RefuseTestCase {
            description: "a view cannot read an external table",
            query: "CREATE VIEW stock AS SELECT qty FROM other",
            expected_reason: "read the setup table",
        },
        RefuseTestCase {
            description: "qualified destination",
            query: "DELETE FROM other.items",
            expected_reason: "schema",
        },
        RefuseTestCase {
            description: "COPY TO is a write to the volume",
            query: "COPY items TO '/Volumes/data/docs/files/items.csv' (FORMAT CSV, HEADER TRUE)",
            expected_reason: "COPY FROM",
        },
        RefuseTestCase {
            description: "do not discard the first record without a header",
            query: "COPY items FROM '/Volumes/data/docs/files/items.csv' (FORMAT CSV, HEADER FALSE)",
            expected_reason: "COPY FROM",
        },
        RefuseTestCase {
            description: "a legacy separator changes CSV field boundaries",
            query: "COPY items FROM '/Volumes/data/docs/files/items.csv' WITH DELIMITER '|' CSV HEADER",
            expected_reason: "COPY FROM",
        },
        RefuseTestCase {
            description: "different table",
            query: "DELETE FROM other",
            expected_reason: "setup table",
        },
        RefuseTestCase {
            description: "returned rows",
            query: "DELETE FROM items RETURNING qty",
            expected_reason: "returning",
        },
        RefuseTestCase {
            description: "implicit assignment cast",
            query: "UPDATE items SET qty = '7'",
            expected_reason: "implicit type conversion",
        },
        RefuseTestCase {
            description: "external read",
            query: "INSERT INTO items SELECT qty, label FROM other",
            expected_reason: "setup table",
        },
        RefuseTestCase {
            description: "duplicate alias",
            query: "INSERT INTO items BY NAME SELECT 1 AS qty, 2 AS qty",
            expected_reason: "duplicate BY NAME",
        },
        RefuseTestCase {
            description: "conflict action",
            query: "INSERT INTO items VALUES (1, 'blue') ON CONFLICT DO NOTHING",
            expected_reason: "on_conflict",
        },
        RefuseTestCase {
            description: "second statement",
            query: "DELETE FROM items; DROP TABLE items",
            expected_reason: "one statement",
        },
    ];
    let setup = ["CREATE TABLE items (qty INTEGER, label VARCHAR)".to_owned()];
    for test_case in test_cases {
        let refusal = analyze_databricks_effect(
            (&setup, &[test_case.query.to_owned()]),
            &["items".to_owned()],
        )
        .expect_err(test_case.description);
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refusal.reason
        );
    }
}
