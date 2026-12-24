//! Databricks conversion of the reader's checked maps into native maps behind the reader's guards.

use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_blocks::maps::main::checked_map::checked_map;
use sqlbabel_blocks::maps::main::map_insert::map_insert;
use sqlbabel_blocks::maps::main::map_keep::map_keep;
use sqlbabel_blocks::maps::main::map_pick_array::map_pick_array;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::variants::main::json_kind_cast::json_kind_cast;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;

const TYPES: &str = "VARCHAR, DECIMAL(38,0)";

fn literal(keys: &[&str]) -> String {
    let entries = keys
        .iter()
        .enumerate()
        .map(|(i, k)| format!("('{k}', CAST(CAST({} AS DECIMAL(1,0)) AS DECIMAL(38,0)))", i + 1))
        .collect::<Vec<_>>();
    checked_map(&entries.join(", "), TYPES)
}

fn input(columns: &str) -> String {
    format!(r#"WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", {columns})"#)
}

fn size(map: &str, columns: &str) -> String {
    identify_raises(&format!(
        r#"{} SELECT CAST(cardinality({map}) AS DECIMAL(9,0)) AS "N" FROM "INPUT""#,
        input(columns)
    ))
    .0
}

fn variant(maps: &[(&str, String)], columns: &str) -> String {
    let setup = helper_statements(&["sqlbabel.json_checked_v7(", "sqlbabel.variant_json_text_v2("]).join(";\n");
    let replaced = maps
        .iter()
        .map(|(name, _)| {
            format!(r#"CAST(sqlbabel.variant_json_text_v2('#0123456789ab', "{name}") AS JSON) AS "{name}""#)
        })
        .collect::<Vec<_>>();
    let projections = maps
        .iter()
        .map(|(name, sql)| format!(r#"{sql} AS "{name}""#))
        .collect::<Vec<_>>();
    let query = identify_raises(&format!(
        r#"SELECT * REPLACE ({}) FROM ({} SELECT {} FROM "INPUT") AS "_sqlbabel_output""#,
        replaced.join(", "),
        input(columns),
        projections.join(", ")
    ))
    .0;
    format!("{setup};\n{query}")
}

fn converted(program: &str) -> Option<String> {
    analyze_databricks(program).ok().map(|result| result.sql)
}

#[test]
fn given_checked_maps_when_converting_then_databricks_keeps_the_readers_guards() {
    let k = r#"'z' AS "K", CAST(7 AS DECIMAL(38,0)) AS "X""#;
    let column = r#""INPUT"."K""#;
    let value = r#"CAST("INPUT"."X" AS DECIMAL(38,0))"#;
    let cases: [(&str, String, Option<&str>); 9] = [
        (
            "distinct literal keys build a plain map",
            size(&literal(&["a", "b"]), k),
            Some("SIZE(MAP('a', CAST(CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS DECIMAL(38,0)), 'b', "),
        ),
        (
            "a repeated literal key keeps the duplicate-key raise",
            size(&literal(&["a", "a"]), k),
            Some("THEN CAST(RAISE_ERROR('sqlbabel:100103#"),
        ),
        (
            "a deleted NULL key matches no entry, as DuckDB's list_contains does",
            size(&map_keep(&literal(&["a", "b"]), &format!("'a', {column}"), false), k),
            Some("-> NOT COALESCE(ARRAY_CONTAINS(ARRAY('a', `INPUT`.`K`), babel_key), FALSE))"),
        ),
        (
            "an update keeps the key where it was",
            size(&map_insert(&literal(&["a", "b"]), "'a'", value, "true"), k),
            Some("TRANSFORM_VALUES(MAP("),
        ),
        (
            "an insert without the flag raises on a present key",
            size(&map_insert(&literal(&["a", "b"]), "'a'", value, "false"), k),
            Some("THEN CAST(RAISE_ERROR('sqlbabel:100103#"),
        ),
        (
            "the VARIANT wrapper's key order is written by sorting the entries",
            variant(&[("R", format!("to_json({})", literal(&["b", "a"])))], k),
            Some("TO_JSON(MAP_FROM_ENTRIES(ARRAY_SORT(MAP_ENTRIES(MAP('b', "),
        ),
        (
            "entries keep NULL values, which Databricks would otherwise drop",
            variant(
                &[
                    ("E", format!("to_json(MAP_ENTRIES({}))", literal(&["a"]))),
                    ("M", format!("to_json({})", literal(&["c"]))),
                ],
                k,
            ),
            Some("'ignoreNullFields', 'false')"),
        ),
        (
            "a key whose text could need escapes is not written",
            variant(
                &[(
                    "R",
                    format!("to_json({})", checked_map(&format!("({column}, {value})"), TYPES)),
                )],
                r#"'a b' AS "K", CAST(7 AS DECIMAL(38,0)) AS "X""#,
            ),
            None,
        ),
        (
            "a JSON key array with a number raises as the reader does",
            variant(
                &[(
                    "R",
                    format!(
                        "to_json({})",
                        map_pick_array(
                            &literal(&["a", "b"]),
                            &json_kind_cast(
                                r#"sqlbabel.json_checked_v7('#0123456789ac', CAST("INPUT"."A" AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'])"#,
                                "ARRAY",
                                &ProvenanceLog::default(),
                            ),
                        )
                    ),
                )],
                r#"'["a",1]' AS "A""#,
            ),
            Some(r#"CASE `INPUT`.`A` WHEN '["a",1]' THEN CAST(RAISE_ERROR('MAP_PICK requires an array of text keys')"#),
        ),
    ];
    let failures = cases
        .into_iter()
        .filter_map(|(description, program, expected)| {
            let actual = converted(&program);
            let found = actual.as_deref().map(|sql| expected.is_some_and(|e| sql.contains(e)));
            (found != expected.map(|_| true)).then(|| format!("{description}: {actual:?}"))
        })
        .collect::<Vec<_>>();
    assert!(failures.is_empty(), "{failures:#?}");
}
