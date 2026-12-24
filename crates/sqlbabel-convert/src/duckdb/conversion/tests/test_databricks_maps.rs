//! Databricks conversion of the reader's checked maps into native maps behind the reader's guards.

use sqlbabel_blocks::arrays::main::json_array_sort::json_array_sort;
use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_blocks::maps::main::checked_map::checked_map;
use sqlbabel_blocks::maps::main::map_insert::map_insert;
use sqlbabel_blocks::maps::main::map_keep::map_keep;
use sqlbabel_blocks::maps::main::map_pick_array::map_pick_array;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::variants::main::json_kind_cast::json_kind_cast;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::tests::test_types::MetricTestCase;

#[test]
fn given_checked_maps_when_converting_then_databricks_keeps_the_readers_guards() {
    let types = "VARCHAR, DECIMAL(38,0)";
    let literal = |keys: &[&str]| {
        let entries = keys
            .iter()
            .enumerate()
            .map(|(i, k)| {
                format!(
                    "('{k}', CAST(CAST({} AS DECIMAL(1,0)) AS DECIMAL(38,0)))",
                    i + 1
                )
            })
            .collect::<Vec<_>>();
        checked_map(&entries.join(", "), types)
    };
    let input = |columns: &str| {
        format!(r#"WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", {columns})"#)
    };
    let row = r#"'z' AS "K", CAST(7 AS DECIMAL(38,0)) AS "X""#;
    let size = |map: &str| {
        identify_raises(&format!(
            r#"{} SELECT CAST(cardinality({map}) AS DECIMAL(9,0)) AS "N" FROM "INPUT""#,
            input(row)
        ))
        .0
    };
    let lookup = |map: &str| {
        identify_raises(&format!(
            r#"{} SELECT CAST(map_extract_value({map}, "INPUT"."K") AS DECIMAL(1,0)) AS "R" FROM "INPUT""#,
            input(row)
        ))
        .0
    };
    let setup = Some(format!(
        "{};\n",
        helper_statements(&[
            "sqlbabel.json_checked_v7(",
            "sqlbabel.variant_json_text_v2("
        ])
        .join(";\n")
    ));
    let variant = |maps: &[(&str, String)], columns: &str| {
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
        identify_raises(&format!(
            r#"SELECT * REPLACE ({}) FROM ({} SELECT {} FROM "INPUT") AS "_sqlbabel_output""#,
            replaced.join(", "),
            input(columns),
            projections.join(", ")
        ))
        .0
    };
    let column = r#""INPUT"."K""#;
    let value = r#"CAST("INPUT"."X" AS DECIMAL(38,0))"#;
    let checked = json_kind_cast(
        r#"sqlbabel.json_checked_v7('#0123456789ac', CAST("INPUT"."A" AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'])"#,
        "ARRAY",
        &ProvenanceLog::default(),
    );
    let sorted = |map: &str| {
        let log = ProvenanceLog::default();
        json_array_sort(
            &json_kind_cast(&format!("to_json(MAP_KEYS({map}))"), "ARRAY", &log),
            &log,
        )
    };
    let numbers = |keys: &[&str]| {
        let entries = keys
            .iter()
            .enumerate()
            .map(|(i, k)| format!("({k}, 'v{i}')"))
            .collect::<Vec<_>>();
        checked_map(&entries.join(", "), "DECIMAL(38,0), VARCHAR")
    };
    let whole = r#"CAST("INPUT"."X" AS DECIMAL(38,0))"#;
    let two = "CAST(CAST(2 AS DECIMAL(1,0)) AS DECIMAL(38,0))";
    let test_cases = [
        MetricTestCase {
            description: "distinct literal keys build a plain map",
            setup: None,
            query: size(&literal(&["a", "b"])),
            expected_sql: Some(
                "SIZE(MAP('a', CAST(CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS DECIMAL(38,0)), 'b', ",
            ),
        },
        MetricTestCase {
            description: "a repeated literal key keeps the duplicate-key raise",
            setup: None,
            query: size(&literal(&["a", "a"])),
            expected_sql: Some("THEN CAST(RAISE_ERROR('sqlbabel:100103#"),
        },
        MetricTestCase {
            description: "a deleted NULL key matches no entry, as DuckDB's list_contains does",
            setup: None,
            query: size(&map_keep(
                &literal(&["a", "b"]),
                &format!("'a', {column}"),
                false,
            )),
            expected_sql: Some(
                "-> NOT COALESCE(ARRAY_CONTAINS(ARRAY('a', `INPUT`.`K`), babel_key), FALSE))",
            ),
        },
        MetricTestCase {
            description: "an update keeps the key where it was",
            setup: None,
            query: size(&map_insert(&literal(&["a", "b"]), "'a'", value, "true")),
            expected_sql: Some("TRANSFORM_VALUES(MAP("),
        },
        MetricTestCase {
            description: "an insert without the flag raises on a present key",
            setup: None,
            query: size(&map_insert(&literal(&["a", "b"]), "'a'", value, "false")),
            expected_sql: Some("THEN CAST(RAISE_ERROR('sqlbabel:100103#"),
        },
        MetricTestCase {
            description: "the VARIANT wrapper's key order is written by sorting the entries",
            setup: setup.clone(),
            query: variant(&[("R", format!("to_json({})", literal(&["b", "a"])))], row),
            expected_sql: Some("TO_JSON(MAP_FROM_ENTRIES(ARRAY_SORT(MAP_ENTRIES(MAP('b', "),
        },
        MetricTestCase {
            description: "entries keep NULL values, which Databricks would otherwise drop",
            setup: setup.clone(),
            query: variant(
                &[
                    ("E", format!("to_json(MAP_ENTRIES({}))", literal(&["a"]))),
                    ("M", format!("to_json({})", literal(&["c"]))),
                ],
                row,
            ),
            expected_sql: Some("'ignoreNullFields', 'false')"),
        },
        MetricTestCase {
            description: "a key whose text could need escapes is not written",
            setup: setup.clone(),
            query: variant(
                &[(
                    "R",
                    format!(
                        "to_json({})",
                        checked_map(&format!("({column}, {value})"), types)
                    ),
                )],
                r#"'a b' AS "K", CAST(7 AS DECIMAL(38,0)) AS "X""#,
            ),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a JSON key array with a number raises as the reader does",
            setup: setup.clone(),
            query: variant(
                &[(
                    "R",
                    format!(
                        "to_json({})",
                        map_pick_array(&literal(&["a", "b"]), &checked)
                    ),
                )],
                r#"'["a",1]' AS "A""#,
            ),
            expected_sql: Some(
                r#"CASE `INPUT`.`A` WHEN '["a",1]' THEN CAST(RAISE_ERROR('MAP_PICK requires an array of text keys')"#,
            ),
        },
        MetricTestCase {
            description: "sorted text keys need no order guard",
            setup: setup.clone(),
            query: variant(&[("R", sorted(&literal(&["b", "a"])))], row),
            expected_sql: Some("TO_JSON(ARRAY_SORT(MAP_KEYS(MAP('b', "),
        },
        MetricTestCase {
            description: "a computed whole-number key beside exact literals keeps the duplicate guard",
            setup: setup.clone(),
            query: variant(&[("R", sorted(&numbers(&[whole, two])))], row),
            expected_sql: Some("TO_JSON(ARRAY_SORT(MAP_KEYS(CASE WHEN SIZE(ARRAY_DISTINCT("),
        },
        MetricTestCase {
            description: "a key of digit text is that whole number, so distinct literal keys need no guard",
            setup: setup.clone(),
            query: variant(
                &[(
                    "R",
                    sorted(&numbers(&[
                        "CAST('02' AS DECIMAL(38,0))",
                        two.replace('2', "1").as_str(),
                    ])),
                )],
                row,
            ),
            expected_sql: Some("TO_JSON(ARRAY_SORT(MAP_KEYS(MAP(CAST(2 AS DECIMAL(38,0)), 'v0', "),
        },
        MetricTestCase {
            description: "a text key reads the value, so a missing key gives NULL",
            setup: None,
            query: lookup(&literal(&["a", "b"])),
            expected_sql: Some("AS DECIMAL(38,0)))[`INPUT`.`K`] AS DECIMAL(1,0))"),
        },
        MetricTestCase {
            description: "a value wider than the read's cast is refused",
            setup: None,
            query: lookup(&checked_map(
                "('a', CAST(CAST(10 AS DECIMAL(2,0)) AS DECIMAL(38,0)))",
                types,
            )),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a whole-number map read by a text key is refused",
            setup: None,
            query: lookup(&numbers(&[two])),
            expected_sql: None,
        },
        MetricTestCase {
            description: "two computed whole-number keys could share a DOUBLE, so they are refused",
            setup: setup.clone(),
            query: variant(
                &[("R", sorted(&numbers(&[whole, &whole.replace('X', "Y")])))],
                r#"'z' AS "K", CAST(7 AS DECIMAL(38,0)) AS "X", CAST(8 AS DECIMAL(38,0)) AS "Y""#,
            ),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let program = format!("{}{}", test_case.setup.unwrap_or_default(), test_case.query);
        let actual = analyze_databricks(&program).ok().map(|result| result.sql);
        assert_eq!(
            actual.as_deref().map(|sql| test_case
                .expected_sql
                .is_some_and(|expected| sql.contains(expected))),
            test_case.expected_sql.map(|_| true),
            "{}: {:?}",
            test_case.description,
            actual
        );
    }
}
