//! Closed inputs still require the registered reader and all its guards.

use sqlbabel_blocks::aggregates::main::frequencies::frequencies;
use sqlbabel_blocks::aggregates::main::multiset_union::multiset_union;
use sqlbabel_blocks::arrays::main::json_array_slice::json_array_slice;
use sqlbabel_blocks::arrays::main::json_array_sort::json_array_sort;
use sqlbabel_blocks::arrays::main::json_arrays_zip::json_arrays_zip;
use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::text::main::json_check::json_check;
use sqlbabel_blocks::variants::main::json_array_cat::json_array_cat;
use sqlbabel_blocks::variants::main::json_array_construct::json_array_construct;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::tests::test_types::MetricTestCase;

#[test]
fn given_a_checked_append_when_slicing_then_count_from_the_extended_end() {
    let log = ProvenanceLog::default();
    let array = r#"sqlbabel.json_checked_v7('#123456789abc', CAST("t"."a" AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'])"#;
    let item = json_array_construct(&["to_json(TRUE)".to_owned()], false, &log);
    let appended = identify_raises(&json_array_cat((array, &item), &log)).0;
    let slice = identify_raises(&json_array_slice(
        (
            &appended,
            "CAST((-CAST(2 AS DECIMAL(1,0))) AS BIGINT)",
            "CAST(CAST(8 AS DECIMAL(1,0)) AS BIGINT)",
        ),
        &log,
    ))
    .0;
    let query = format!(
        r#"SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#123456789abc', "r") AS JSON) AS "r") FROM (
        WITH "t" AS (SELECT '[1,2]' AS "a") SELECT {slice} AS "r" FROM "t") AS result"#
    );
    let program = format!("{};{query}", helper_statements(&[&query]).join(";"));
    let test_cases = [
        MetricTestCase {
            description: "the last two elements include the appended boolean",
            setup: None,
            query: program.clone(),
            expected_sql: Some(
                "WITH `t` AS (SELECT '[1,2]' AS `a`) SELECT CASE `t`.`a` WHEN '[1,2]' THEN CONCAT('[', ARRAY_JOIN(SLICE(ARRAY_APPEND(CAST(ARRAY('1', '2') AS ARRAY<STRING>), 'true'), 2, 2), ','), ']') END AS `r` FROM `t`",
            ),
        },
        MetricTestCase {
            description: "unproved array type refuses",
            setup: None,
            query: program.replace("'[1,2]'", "'1'"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "changed half-open boundary refuses",
            setup: None,
            query: program.replace("END) + 1,", "END) + 2,"),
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
fn given_sorted_bags_when_combining_then_preserve_maximum_multiplicity() {
    let array = r#"list_transform([sqlbabel.json_checked_v7('#123456789abc', CAST("t"."a" AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'])], lambda j: (CASE WHEN j IS NULL OR json_type(j) = 'NULL' THEN NULL WHEN json_type(j) <> 'ARRAY' THEN CAST(json_array(j) AS JSON) ELSE j END))[1]"#;
    let bags = multiset_union(array, "");
    let sorted = identify_raises(&json_array_sort(&bags, &ProvenanceLog::default())).0;
    let query = format!(
        r#"SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#123456789abc', "r") AS JSON) AS "r") FROM (
        WITH "t" AS (SELECT '[2,2,null]' AS "a" UNION ALL SELECT '[2,3]')
        SELECT {sorted} AS "r" FROM "t") AS result"#
    );
    let program = format!("{};{query}", helper_statements(&[&query]).join(";"));
    let test_cases = [
        MetricTestCase {
            description: "repeat each distinct value up to the largest count in any input array",
            setup: None,
            query: program.clone(),
            expected_sql: Some(
                "WITH `t` AS (SELECT '[2,2,null]' AS `a` UNION ALL SELECT '[2,3]' AS `a`) SELECT TO_JSON(ARRAY_SORT(TRANSFORM(ARRAY(COLLECT_LIST(FILTER(FROM_JSON(`a`, 'ARRAY<BIGINT>'), v -> v IS NOT NULL))), bags -> FLATTEN(TRANSFORM(ARRAY_DISTINCT(FLATTEN(bags)), x -> ARRAY_REPEAT(x, ARRAY_MAX(TRANSFORM(bags, b -> SIZE(FILTER(b, y -> y = x))))))))[0])) AS `r` FROM `t`",
            ),
        },
        MetricTestCase {
            description: "minimum multiplicity refuses",
            setup: None,
            query: program.replace("list_max", "list_min"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "mixed array element types refuse",
            setup: None,
            query: program.replace("[2,3]", r#"[2,"3"]"#),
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
fn given_bitmap_positions_when_rendering_then_preserve_the_guard_and_one_based_order() {
    let query = r#"SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#123456789abc', "a") AS JSON) AS "a") FROM (
        WITH "t" AS (SELECT CAST(4 AS DECIMAL(38,0)) AS "position")
        SELECT list_transform([list_distinct(list(CAST("t"."position" AS HUGEINT)))], lambda bits:
        CASE WHEN list_min(bits) < 0 OR list_max(bits) >= 32768 THEN CAST(CAST('Bitmap bit position outside 0 to 32767' AS INTEGER) AS "NULL")
        ELSE to_json(list_transform(list_sort(coalesce(bits,[])), lambda p: p + 1)) END)[1] AS "a" FROM "t") AS result"#;
    let program = format!("{};{query}", helper_statements(&[query]).join(";"));
    let bucket = r#"WITH "t" AS (SELECT CAST(32768.5 AS DECIMAL(10,1)) AS "x")
        SELECT CAST(list_transform([CAST("t"."x" AS HUGEINT)], lambda n:
        CASE WHEN n > 0 THEN (n-1) // 32768 + 1 ELSE n // 32768 END)[1] AS DECIMAL(9,0)) AS "b" FROM "t""#;
    let test_cases = [
        MetricTestCase {
            description: "decimal positions round before choosing a signed bucket",
            setup: None,
            query: bucket.to_owned(),
            expected_sql: Some(
                "WITH `t` AS (SELECT CAST(CAST('32768.5' AS DECIMAL(6,1)) AS DECIMAL(10,1)) AS `x`) SELECT CAST(CASE WHEN CAST(ROUND(`x`, 0) AS BIGINT) > 0 THEN ((CAST(ROUND(`x`, 0) AS BIGINT) - 1) DIV 32768) + 1 ELSE CAST(ROUND(`x`, 0) AS BIGINT) DIV 32768 END AS DECIMAL(9,0)) AS `b` FROM `t`",
            ),
        },
        MetricTestCase {
            description: "different origin for positive positions refuses",
            setup: None,
            query: bucket.replace("n-1", "n+1"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "relative positions are distinct, sorted and one-based",
            setup: None,
            query: program.clone(),
            expected_sql: Some(
                "WITH `t` AS (SELECT CAST(CAST('4' AS INT) AS DECIMAL(38,0)) AS `position`) SELECT TRANSFORM(ARRAY(COLLECT_SET(CAST(`position` AS BIGINT))), xs -> CASE WHEN ARRAY_MIN(xs) < 0 OR ARRAY_MAX(xs) >= 32768 THEN RAISE_ERROR('Bitmap bit position outside 0 to 32767') ELSE TO_JSON(TRANSFORM(ARRAY_SORT(xs), p -> p + 1)) END)[0] AS `a` FROM `t`",
            ),
        },
        MetricTestCase {
            description: "wrong boundary refuses",
            setup: None,
            query: program.replace(">= 32768", "> 32768"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "changed origin refuses",
            setup: None,
            query: program.replace("p + 1", "p + 2"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "hidden filter refuses",
            setup: None,
            query: program.replace("FROM \"t\")", "FROM \"t\" WHERE false)"),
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
fn given_ranked_keys_when_translating_then_require_the_complete_histogram() {
    let ranks = frequencies(r#""t"."x""#, " OVER ()", 2, 4);
    let query = format!(
        r#"SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#123456789abc', "r") AS JSON) AS "r") FROM (WITH t AS (SELECT CAST(1 AS DECIMAL(1,0)) AS n, 'a' AS x) SELECT {ranks} AS r FROM t) AS result"#
    );
    let program = format!("{};{query}", helper_statements(&[&query]).join(";"));
    let test_cases = [
        MetricTestCase {
            description: "rank two checks three counts for ties",
            setup: None,
            query: program.clone(),
            expected_sql: Some(
                "WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `n`, 'a' AS `x`) SELECT TRANSFORM(ARRAY(COLLECT_LIST(`x`) OVER ()), xs -> TRANSFORM(ARRAY(REVERSE(ARRAY_SORT(TRANSFORM(ARRAY_DISTINCT(xs), x -> NAMED_STRUCT('n', SIZE(FILTER(xs, y -> y = x)), 'v', x))))), es -> CASE WHEN SIZE(es) > 4 THEN RAISE_ERROR('Top-k input exceeds the proven counter capacity') WHEN SIZE(ARRAY_DISTINCT(TRANSFORM(SLICE(es, 1, 3), e -> e.n))) < SIZE(SLICE(es, 1, 3)) THEN RAISE_ERROR('Top-k frequencies tie within the requested ranks') ELSE CONCAT('[', ARRAY_JOIN(TRANSFORM(SLICE(es, 1, 2), e -> CONCAT('[', SUBSTRING(TO_JSON(ARRAY(e.v)), 2, LENGTH(TO_JSON(ARRAY(e.v))) - 2), ',', CAST(e.n AS STRING), ']')), ','), ']') END)[0])[0] AS `r` FROM `t`",
            ),
        },
        MetricTestCase {
            description: "changed capacity comparison refuses",
            setup: None,
            query: program.replace("len(entries) > 4", "len(entries) >= 4"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "unchecked tie at the boundary refuses",
            setup: None,
            query: program.replace("entries[:3]", "entries[:2]"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "changed output bound refuses",
            setup: None,
            query: program.replace("65536", "65537"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "swapped value and count refuse",
            setup: None,
            query: program.replace("e[2],e[1]", "e[1],e[2]"),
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

#[test]
fn given_checked_vectors_when_truncating_then_write_the_readers_exponent_text() {
    let query = r#"SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#123456789abc', "r") AS JSON) AS "r") FROM (WITH t AS (SELECT CAST(1 AS DECIMAL(1,0)) AS n, '[3,-4.5,12]' AS a)
        SELECT list_transform([list_transform([list_transform([
        sqlbabel.json_checked_v7('#0123456789ab', CAST("t"."a" AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'])
        ], lambda j: (CASE WHEN j IS NULL OR json_type(j) = 'NULL' THEN NULL WHEN json_type(j) <> 'ARRAY' THEN CAST(json_array(j) AS JSON) ELSE j END))[1]],
        lambda a: CASE WHEN a IS NULL THEN NULL WHEN json_type(a) = 'ARRAY' AND json_array_length(a) = 3
        AND list_count(list_filter(CAST(a AS JSON[]), lambda x: json_type(x) IN ('BIGINT','UBIGINT','DOUBLE') AND isfinite(try_cast(x AS FLOAT)))) = 3
        THEN CAST(CAST(a AS FLOAT[]) AS DOUBLE[]) ELSE CAST(CAST('VECTOR requires the declared number of finite numeric elements in range' AS INTEGER) AS "NULL") END)[1]],
        lambda v: CASE WHEN v IS NULL THEN NULL ELSE CAST('[' || array_to_string(list_transform(v[:2], lambda x: printf('%.15e', x)), ',') || ']' AS JSON) END)[1] AS r FROM t) AS result"#;
    let program = format!("{};{query}", helper_statements(&[query]).join(";"));
    let test_cases = [
        MetricTestCase {
            description: "the first two components keep the reader's exponent text",
            setup: None,
            query: program.clone(),
            expected_sql: Some(
                "WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `n`, '[3,-4.5,12]' AS `a`) SELECT CASE WHEN `t`.`a` IS NULL THEN NULL ELSE CONCAT('[', ARRAY_JOIN(TRANSFORM(SLICE(FROM_JSON(`t`.`a`, 'ARRAY<DOUBLE>'), 1, 2), v -> FORMAT_STRING('%.15e', v)), ','), ']') END AS `r` FROM `t`",
            ),
        },
        MetricTestCase {
            description: "a component FLOAT rounds refuses",
            setup: None,
            query: program.replace("[3,-4.5,12]", "[3,-4.1,12]"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a vector of another dimension refuses",
            setup: None,
            query: program.replace("[3,-4.5,12]", "[3,-4.5]"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "another number format refuses",
            setup: None,
            query: program.replace("%.15e", "%.6e"),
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
fn given_closed_json_texts_when_checking_then_map_each_text_to_the_readers_verdict() {
    let parsed = "sqlbabel.json_checked_v7('#0123456789ab', CAST(src AS VARCHAR), true, CAST([] AS VARCHAR[]), ['$'])";
    let check = json_check(r#""t"."a""#, parsed);
    let rows = [
        r#"'[1,]'"#,
        r#"'{"a":}'"#,
        r#"'{"a":[1,2]}'"#,
        "'[1'",
        "'<x>'",
        "NULL",
    ];
    let input = rows
        .iter()
        .enumerate()
        .map(|(i, text)| {
            format!(
                "SELECT CAST({} AS DECIMAL(1,0)) AS n, CAST({text} AS VARCHAR) AS a",
                i + 1
            )
        })
        .collect::<Vec<_>>()
        .join(" UNION ALL ");
    let query = format!("WITH t AS ({input}) SELECT ({check} IS NULL) AS ok FROM t");
    let program = format!("{};{query}", helper_statements(&[&query]).join(";"));
    let test_cases = [
        MetricTestCase {
            description: "trailing commas, missing values, documents, open brackets and markup",
            setup: None,
            query: program.clone(),
            expected_sql: Some(
                r#"WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `n`, CAST('[1,]' AS STRING) AS `a` UNION ALL SELECT CAST(CAST('2' AS INT) AS DECIMAL(1,0)) AS `n`, CAST('{"a":}' AS STRING) AS `a` UNION ALL SELECT CAST(CAST('3' AS INT) AS DECIMAL(1,0)) AS `n`, CAST('{"a":[1,2]}' AS STRING) AS `a` UNION ALL SELECT CAST(CAST('4' AS INT) AS DECIMAL(1,0)) AS `n`, CAST('[1' AS STRING) AS `a` UNION ALL SELECT CAST(CAST('5' AS INT) AS DECIMAL(1,0)) AS `n`, CAST('<x>' AS STRING) AS `a` UNION ALL SELECT CAST(CAST('6' AS INT) AS DECIMAL(1,0)) AS `n`, CAST(NULL AS STRING) AS `a`) SELECT (CASE WHEN `a` IS NULL THEN CAST(NULL AS BOOLEAN) WHEN `a` = '[1,]' THEN CAST(NULL AS BOOLEAN) WHEN `a` = '{"a":}' THEN TRUE WHEN `a` = '{"a":[1,2]}' THEN CAST(NULL AS BOOLEAN) WHEN `a` = '[1' THEN TRUE WHEN `a` = '<x>' THEN TRUE ELSE CAST(RAISE_ERROR('a text outside the closed input') AS BOOLEAN) END IS NULL) AS `ok` FROM `t`"#,
            ),
        },
        MetricTestCase {
            description: "a leading-zero number refuses",
            setup: None,
            query: program.replace("[1,2]", "[007]"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a second key refuses",
            setup: None,
            query: program.replace(r#"{"a":[1,2]}"#, r#"{"a":1,"b":2}"#),
            expected_sql: None,
        },
        MetricTestCase {
            description: "text the reader cannot read refuses",
            setup: None,
            query: program.replace("'[1'", "'[1]]'"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a read that does not try refuses",
            setup: None,
            query: program.replace("CAST(src AS VARCHAR), true", "CAST(src AS VARCHAR), false"),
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
