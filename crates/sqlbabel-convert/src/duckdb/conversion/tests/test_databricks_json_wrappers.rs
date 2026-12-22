//! Registered output wrappers must keep scalar nulls and map precedence.

use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::variants::main::json_array_construct::json_array_construct;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::tests::test_types::MetricTestCase;

#[test]
fn given_overlapping_maps_when_concatenating_then_the_right_value_wins() {
    let map = |n: i32| {
        format!(
            r#"list_transform([list_filter([('k', CAST(CAST({n} AS DECIMAL(1,0)) AS DECIMAL(38,0))), ('a', CAST(CAST(2 AS DECIMAL(1,0)) AS DECIMAL(38,0)))], lambda pair: pair[1] IS NOT NULL)], lambda pairs: CASE WHEN list_unique(list_transform(pairs, lambda pair: pair[1])) < len(pairs) THEN CAST(CAST(CAST('sqlbabel:100103#?: Duplicate field key' AS INTEGER) AS "NULL") AS MAP(VARCHAR, DECIMAL(38,0))) ELSE map_from_entries(pairs) END)[1]"#
        )
    };
    let merged = identify_raises(&format!("to_json(list_transform([({}, {})], lambda maps: CASE WHEN maps[1] IS NOT NULL AND maps[2] IS NOT NULL THEN map_concat(maps[1], maps[2]) END)[1])",map(1),map(8))).0;
    let query = format!(
        r#"SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#123456789abc', "r") AS JSON) AS "r") FROM (WITH t AS (SELECT CAST(1 AS DECIMAL(1,0)) AS x) SELECT {merged} AS r FROM t) AS result"#
    );
    let program = format!("{};{query}", helper_statements(&[&query]).join(";"));
    let test_cases = [
        MetricTestCase {
            description: "the second k replaces the first and the output sorts a before k",
            setup: None,
            query: program.clone(),
            expected_sql: Some(
                r#"WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `x`) SELECT CONCAT('{', '"a":', '2', ',', '"k":', '8', '}') AS `r` FROM `t`"#,
            ),
        },
        MetricTestCase {
            description: "reversing precedence refuses",
            setup: None,
            query: program.replace(
                "map_concat(maps[1], maps[2])",
                "map_concat(maps[2], maps[1])",
            ),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let actual = analyze_databricks(&test_case.query);
        assert_eq!(
            actual.ok().map(|result| result.sql).as_deref(),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_text_that_looks_like_json_when_wrapping_then_keep_it_quoted() {
    let item = json_array_construct(
        &[r#"to_json("t"."s")"#.to_owned()],
        false,
        &ProvenanceLog::default(),
    );
    let wrapped = identify_raises(&format!(
        r#"(CASE WHEN "t"."s" IS NULL THEN NULL ELSE {item} END)"#
    ))
    .0;
    let query = format!(
        r#"SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#123456789abc', "r") AS JSON) AS "r") FROM (WITH t AS (SELECT '[1]' AS s) SELECT {wrapped} AS r FROM t) AS result"#
    );
    let program = format!("{};{query}", helper_statements(&[&query]).join(";"));
    let test_cases = [
        MetricTestCase {
            description: "array-shaped text is one string element",
            setup: None,
            query: program.clone(),
            expected_sql: Some(
                "WITH `t` AS (SELECT '[1]' AS `s`) SELECT CASE WHEN `t`.`s` IS NULL THEN NULL ELSE TO_JSON(ARRAY(`t`.`s`)) END AS `r` FROM `t`",
            ),
        },
        MetricTestCase {
            description: "reversing the SQL null guard refuses",
            setup: None,
            query: program.replace("IS NULL THEN NULL ELSE", "IS NOT NULL THEN NULL ELSE"),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let actual = analyze_databricks(&test_case.query);
        assert_eq!(
            actual.ok().map(|result| result.sql).as_deref(),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}
