//! Closed inputs still require the registered reader and all its guards.

use sqlbabel_blocks::arrays::main::json_arrays_zip::json_arrays_zip;
use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::tests::test_types::MetricTestCase;

#[test]
fn given_checked_vectors_when_reducing_then_keep_width_and_empty_group_guards() {
    let query = r#"WITH t AS (SELECT CAST(1 AS DECIMAL(1,0)) AS n, '[4,-2]' AS a)
        SELECT CAST(list_transform([list_filter(list(list_transform([list_transform([
        sqlbabel.json_checked_v7('#0123456789ab', CAST("t"."a" AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'])
        ], lambda j: (CASE WHEN j IS NULL OR json_type(j) = 'NULL' THEN NULL WHEN json_type(j) <> 'ARRAY' THEN CAST(json_array(j) AS JSON) ELSE j END))[1]],
        lambda a: CASE WHEN a IS NULL THEN NULL WHEN json_type(a) = 'ARRAY' AND json_array_length(a) = 2
        AND list_count(list_filter(CAST(a AS JSON[]), lambda x: json_type(x) IN ('BIGINT','UBIGINT') AND try_cast(x AS INTEGER) IS NOT NULL)) = 2
        THEN CAST(CAST(a AS INTEGER[]) AS DOUBLE[]) ELSE CAST(CAST('VECTOR requires the declared number of finite numeric elements in range' AS INTEGER) AS "NULL") END)[1]),
        lambda v: v IS NOT NULL)], lambda vs: CASE WHEN len(vs) > 0 THEN list_transform(range(1, 2 + 1), lambda i:
        list_transform([list_transform(vs, lambda v: v[i])], lambda xs: list_max(xs))[1]) END)[1] AS INTEGER[2]) AS r FROM t"#;
    let program = format!("{};{query}", helper_statements(&[query]).join(";"));
    let test_cases = [
        MetricTestCase {
            description: "integer maximum keeps both components",
            setup: None,
            query: program.clone(),
            expected_sql: Some(
                "WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `n`, '[4,-2]' AS `a`) SELECT CASE WHEN COUNT(`t`.`a`) > 0 THEN ARRAY(CAST(MAX(FROM_JSON(`t`.`a`, 'ARRAY<DOUBLE>')[0]) AS INT), CAST(MAX(FROM_JSON(`t`.`a`, 'ARRAY<DOUBLE>')[1]) AS INT)) END AS `r` FROM `t`",
            ),
        },
        MetricTestCase {
            description: "wrong dimension refuses",
            setup: None,
            query: program.replace("[4,-2]", "[4]"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "fractional integer refuses",
            setup: None,
            query: program.replace("[4,-2]", "[4,-2.5]"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a null slot is not a missing vector",
            setup: None,
            query: program.replace("[4,-2]", "[null,-2]"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "changed accumulation bound refuses",
            setup: None,
            query: program.replace("len(vs) > 0", "len(vs) > 1"),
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
