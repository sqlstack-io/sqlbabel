//! Closed inputs still require the registered reader and all its guards.

use sqlbabel_blocks::arrays::main::json_arrays_zip::json_arrays_zip;
use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::tests::test_types::MetricTestCase;

#[test]
fn given_checked_arrays_when_zipping_then_keep_null_slots_and_reject_changed_guards() {
    let arrays = ["a", "b"].map(|key| {
        format!(r#"sqlbabel.json_checked_v7('#123456789abc', CAST("t"."{key}" AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'])"#)
    });
    let zip = identify_raises(&json_arrays_zip(&arrays, &ProvenanceLog::default())).0;
    let query = format!(
        r#"SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#123456789abc', "r") AS JSON) AS "r") FROM (WITH t AS (SELECT CAST(1 AS DECIMAL(1,0)) AS n, '[1,null]' AS a, '[true]' AS b) SELECT {zip} AS r FROM t) AS result"#
    );
    let program = format!("{};{query}", helper_statements(&[&query]).join(";"));
    let writer = helper_statements(&["sqlbabel.variant_json_text_v2("]).join(";");
    let test_cases = [
        MetricTestCase {
            description: "JSON null remains an element and missing positions become null",
            setup: None,
            query: program.clone(),
            expected_sql: Some(
                "WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `n`, '[1,null]' AS `a`, '[true]' AS `b`) SELECT CONCAT('[', ARRAY_JOIN(TRANSFORM(ARRAYS_ZIP(CASE `t`.`a` WHEN '[1,null]' THEN CAST(ARRAY('1', 'null') AS ARRAY<STRING>) END, CASE `t`.`b` WHEN '[true]' THEN CAST(ARRAY('true') AS ARRAY<STRING>) END), z -> CONCAT('{', DECODE(UNHEX('222431223A'), 'UTF-8'), COALESCE(z.`0`, 'null'), ',', DECODE(UNHEX('222432223A'), 'UTF-8'), COALESCE(z.`1`, 'null'), '}')), ','), ']') AS `r` FROM `t`",
            ),
        },
        MetricTestCase {
            description: "nested exponents refuse",
            setup: None,
            query: program.replace("[true]", "[1e30]"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "scaled values refuse",
            setup: None,
            query: program.replace("[true]", "[1.20]"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "changed reader flag refuses",
            setup: None,
            query: program.replace("false, CAST([]", "true, CAST([]"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "shortest array bound refuses",
            setup: None,
            query: program.replace("list_max", "list_min"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "missing reader refuses",
            setup: None,
            query: format!("{writer};{query}"),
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
