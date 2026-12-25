//! Checked JSON programs must retain their helpers and distinguish typed literals.

use sqlbabel_blocks::arrays::main::json_array_range::json_array_range;
use sqlbabel_blocks::arrays::main::json_array_reverse::json_array_reverse;
use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::semi_structured::main::json_get_computed::json_get_computed;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::tests::test_types::{IntegerJsonTestCase, MetricTestCase};

#[test]
fn given_variant_writers_when_sorting_objects_then_preserve_array_order_and_key_case() {
    let query = r#"SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#123456789abc', "raw") AS JSON) AS "raw") FROM (WITH t AS (SELECT CAST(1 AS DECIMAL(1,0)) AS n, json('[3,{"a":1,"A":2}]') AS v) SELECT sqlbabel.variant_text_v2('#0123456789ab', "t"."v") AS s, md5(sqlbabel.variant_json_text_v2('#abcd12345678', "t"."v")) AS digest, "t"."v" AS raw FROM t) AS result"#;
    let program = format!("{};{query}", helper_statements(&[query]).join(";"));
    let test_cases = [
        MetricTestCase {
            description: "the digest and both text outputs use the same bytes",
            setup: None,
            query: program.clone(),
            expected_sql: Some(
                r#"WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `n`, '[3,{"A":2,"a":1}]' AS `v`) SELECT CASE WHEN `t`.`v` = 'null' THEN NULL WHEN SUBSTRING(`t`.`v`, 1, 1) = '"' THEN CAST(PARSE_JSON(`t`.`v`) AS STRING) ELSE `t`.`v` END AS `s`, MD5(`t`.`v`) AS `digest`, `t`.`v` AS `raw` FROM `t`"#,
            ),
        },
        MetricTestCase {
            description: "an empty quoted path step fails during binding",
            setup: None,
            query: program.replace(
                r#""t"."v" AS raw"#,
                r#"json_extract("t"."v", '$.""') AS raw"#,
            ),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a twenty-digit index fails even if all but one digit are zeros",
            setup: None,
            query: program.replace(
                r#""t"."v" AS raw"#,
                r#"json_extract("t"."v", '$[00000000000000000001]') AS raw"#,
            ),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a nested duplicate key cannot be discarded",
            setup: None,
            query: program.replace("\"A\":2", "\"a\":2"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "an exponent may raise a fidelity error while sorting",
            setup: None,
            query: program.replace("\"A\":2", "\"A\":2e30"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "the wrapper cannot rewrite a different field",
            setup: None,
            query: program.replace("AS JSON) AS \"raw\"", "AS JSON) AS \"digest\""),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a missing text writer must refuse",
            setup: None,
            query: format!(
                "{};{query}",
                helper_statements(&["sqlbabel.variant_json_text_v2("]).join(";")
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
fn given_computed_key_when_reading_a_star_then_match_the_literal_key() {
    let get = json_get_computed(
        r#""INPUT"."V""#,
        (r#""INPUT"."K""#, false),
        &ProvenanceLog::default(),
    );
    let query = format!(
        r#"SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#123456789abc', "a") AS JSON) AS "a") FROM (WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS n, json('{{"a":1,"*":null}}') AS "V", '*' AS "K") SELECT {get} AS a FROM "INPUT") AS result"#
    );
    let program = format!("{};{query}", helper_statements(&[&query]).join(";"));
    let test_cases = [
        MetricTestCase {
            description: "JSON null survives a hit and only a miss returns SQL NULL",
            setup: None,
            query: program.clone(),
            expected_sql: Some(
                r#"WITH `INPUT` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `n`, '{"*":null,"a":1}' AS `V`, '*' AS `K`) SELECT CASE `INPUT`.`V` WHEN '{"*":null,"a":1}' THEN CASE `INPUT`.`K` WHEN '*' THEN 'null' WHEN 'a' THEN '1' END END AS `a` FROM `INPUT`"#,
            ),
        },
        MetricTestCase {
            description: "a different special key changes the meaning of the path",
            setup: None,
            query: program.replace("IN ('', '*')", "IN ('', 'a')"),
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
fn given_array_range_when_writing_json_then_keep_the_zero_step_guard() {
    let args = (
        r#"CAST("INPUT"."LO" AS BIGINT)"#,
        "CAST(CAST(5 AS DECIMAL(1,0)) AS BIGINT)",
        "CAST(CAST(0 AS DECIMAL(1,0)) AS BIGINT)",
    );
    let (range, _) = identify_raises(&json_array_range(args, &ProvenanceLog::default()));
    let query = format!(
        r#"SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#123456789abc', "a") AS JSON) AS "a") FROM (WITH "INPUT" AS (SELECT CAST(0 AS DECIMAL(10,0)) AS "LO") SELECT {range} AS a FROM "INPUT") AS result"#
    );
    let program = format!("{};{query}", helper_statements(&[&query]).join(";"));
    let expected = "WITH `INPUT` AS (SELECT CAST(CAST('0' AS INT) AS DECIMAL(10,0)) AS `LO`) SELECT CASE WHEN CAST(`LO` AS BIGINT) IS NULL OR 5L IS NULL OR 0L IS NULL THEN NULL WHEN 0L = 0 THEN CAST(RAISE_ERROR('sqlbabel:100050#4c1ca59fb647: step size cannot be zero') AS STRING) WHEN (0L > 0 AND CAST(`LO` AS BIGINT) < 5L) OR (0L < 0 AND CAST(`LO` AS BIGINT) > 5L) THEN TO_JSON(SEQUENCE(CAST(`LO` AS BIGINT), 5L - IF(0L > 0, 1L, -1L), 0L)) ELSE '[]' END AS `a` FROM `INPUT`";
    let test_cases = [
        MetricTestCase {
            description: "the registered site raises before the range is evaluated",
            setup: None,
            query: program.clone(),
            expected_sql: Some(expected),
        },
        MetricTestCase {
            description: "a changed guard must refuse",
            setup: None,
            query: program.replace("q['p'] = 0", "q['p'] = 1"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "an inclusive upper bound is not a range",
            setup: None,
            query: program.replace("range(q[", "generate_series(q["),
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
fn given_mixed_array_when_reversing_then_keep_json_null_and_nested_arrays() {
    let checked = r#"sqlbabel.json_checked_v7('#0123456789ab', CAST("t"."doc" AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'])"#;
    let reverse = json_array_reverse(checked, &ProvenanceLog::default());
    let query = format!(
        r#"SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#123456789abc', "r") AS JSON) AS "r") FROM (WITH t AS (SELECT '[1,null,[2,3]]' AS doc) SELECT {reverse} AS r FROM t) AS result"#
    );
    let program = format!("{};{query}", helper_statements(&[&query]).join(";"));
    let test_cases = [
        MetricTestCase {
            description: "reverse the outer array only",
            setup: None,
            query: program.clone(),
            expected_sql: Some(
                "WITH `t` AS (SELECT '[1,null,[2,3]]' AS `doc`) SELECT CASE `t`.`doc` WHEN '[1,null,[2,3]]' THEN CONCAT('[', ARRAY_JOIN(REVERSE(CAST(ARRAY('1', 'null', '[2,3]') AS ARRAY<STRING>)), ','), ']') ELSE CAST(NULL AS STRING) END AS `r` FROM `t`",
            ),
        },
        MetricTestCase {
            description: "nested exponent triggers the checked JSON error",
            setup: None,
            query: program.replace("[2,3]", r#"{"x":[1e-7]}"#),
            expected_sql: None,
        },
        MetricTestCase {
            description: "large exponent survives canonical serialization",
            setup: None,
            query: program.replace("[1,null,[2,3]]", "[1e+30]"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "different outer cast",
            setup: None,
            query: program.replace("AS JSON) AS \"r\"", "AS VARCHAR) AS \"r\""),
            expected_sql: None,
        },
        MetricTestCase {
            description: "changed array index",
            setup: None,
            query: program.replace("'$[*]'", "'$[0]'"),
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
fn given_checked_boolean_when_converting_then_verify_the_whole_program() {
    let query = r#"WITH t AS (SELECT 'true' AS doc UNION ALL SELECT '"true"' UNION ALL SELECT 'null')
        SELECT list_transform([CAST(sqlbabel.json_checked_v7('#0123456789ab', CAST("t"."doc" AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$']) AS JSON)], lambda v: CASE WHEN json_type(v) IN ('BOOLEAN') THEN CAST(v AS BOOLEAN) END)[1] AS flag FROM t"#;
    let mut setup = helper_statements(&[query]);
    let program = format!("{};{query}", setup.join(";"));
    setup.swap(1, 2);
    let test_cases = [
        MetricTestCase {
            description: "only an unquoted boolean becomes a boolean",
            setup: None,
            query: program.clone(),
            expected_sql: Some(
                r#"WITH `t` AS (SELECT 'true' AS `doc` UNION ALL SELECT '"true"' AS `doc` UNION ALL SELECT 'null' AS `doc`) SELECT CASE WHEN `t`.`doc` IN ('true','false') THEN CAST(`t`.`doc` AS BOOLEAN) END AS `flag` FROM `t`"#,
            ),
        },
        MetricTestCase {
            description: "quoted exponent markers are ordinary text",
            setup: None,
            query: program.replace("SELECT 'true'", r#"SELECT '["eE"]'"#),
            expected_sql: Some(
                r#"WITH `t` AS (SELECT '["eE"]' AS `doc` UNION ALL SELECT '"true"' AS `doc` UNION ALL SELECT 'null' AS `doc`) SELECT CASE WHEN `t`.`doc` IN ('true','false') THEN CAST(`t`.`doc` AS BOOLEAN) END AS `flag` FROM `t`"#,
            ),
        },
        MetricTestCase {
            description: "helper chain omitted",
            setup: None,
            query: query.to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "helper order changed",
            setup: None,
            query: format!("{};{query}", setup.join(";")),
            expected_sql: None,
        },
        MetricTestCase {
            description: "changed validation",
            setup: None,
            query: program.replace("json_valid(json_source)", "true"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "malformed input",
            setup: None,
            query: program.replace("SELECT 'true'", "SELECT 'tru'"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "surrogate escape rejected by the checked reader",
            setup: None,
            query: program.replace("SELECT 'true'", r#"SELECT '"\ud83d\ude00"'"#),
            expected_sql: None,
        },
        MetricTestCase {
            description: "duplicate key",
            setup: None,
            query: program.replace("SELECT 'true'", r#"SELECT '{"x":1,"x":2}'"#),
            expected_sql: None,
        },
        MetricTestCase {
            description: "changed type guard",
            setup: None,
            query: program.replace("IN ('BOOLEAN')", "IN ('VARCHAR')"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "appended command",
            setup: None,
            query: format!("{program};SELECT 1"),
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
fn given_integer_text_when_reading_it_as_json_then_cast_only_exact_integers_to_string() {
    let test_cases = [
        IntegerJsonTestCase {
            description: "a BIGINT",
            value: "CAST(-9223372036854775808 AS BIGINT)",
            expected_string_cast: true,
        },
        IntegerJsonTestCase {
            description: "an 18-digit DECIMAL without scale",
            value: "CAST(617700169957507071 AS DECIMAL(18,0))",
            expected_string_cast: true,
        },
        IntegerJsonTestCase {
            description: "a 19-digit DECIMAL, which may pass 64 bits",
            value: "CAST(1 AS DECIMAL(19,0))",
            expected_string_cast: false,
        },
        IntegerJsonTestCase {
            description: "a HUGEINT",
            value: "CAST(1 AS HUGEINT)",
            expected_string_cast: false,
        },
        IntegerJsonTestCase {
            description: "a DECIMAL with a scale, whose text keeps its zeros",
            value: "CAST(1 AS DECIMAL(18,2))",
            expected_string_cast: false,
        },
        IntegerJsonTestCase {
            description: "a DOUBLE, whose text DuckDB and Databricks spell differently",
            value: "CAST(1 AS DOUBLE)",
            expected_string_cast: false,
        },
    ];
    for test_case in test_cases {
        let query = format!(
            "WITH t AS (SELECT {} AS n) SELECT json(CAST(t.n AS VARCHAR)) AS j FROM t",
            test_case.value
        );
        let actual = analyze_databricks(&query).ok().map(|result| result.sql);
        assert_eq!(
            actual
                .as_deref()
                .is_some_and(|sql| sql.contains("SELECT CAST(`t`.`n` AS STRING) AS `j`")),
            test_case.expected_string_cast,
            "{}: {actual:?}",
            test_case.description
        );
    }
}
