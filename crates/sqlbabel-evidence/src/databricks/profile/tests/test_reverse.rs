//! A converted query goes through the Databricks journal and back to DuckDB replay.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::json;
use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::cases::main::load_cases::load_cases;
use crate::databricks::journal::main::import_databricks_journal::import_databricks_journal;
use crate::databricks::profile::main::databricks_evidence::databricks_evidence;
use crate::databricks::profile::tests::test_types::{
    CountTestCase, ReturningTestCase, ReverseTestCase, TargetQuery,
};
use crate::replay::models::ReplayedStatement;
use crate::results::main::content_sha256::content_sha256;
use crate::results::models::EffectReceipt;
use crate::reverse::main::verify_reverse_cases::verify_reverse_cases;
use crate::reverse::main::write_reverse_pending::write_reverse_pending;
use crate::reverse::types::ReverseTarget;
use crate::verify::models::{ErrorCheck, VerifyInputs};

#[test]
fn given_a_missing_create_count_when_replayed_then_require_a_full_ctas_read() {
    let reading = |rows| json!({"columns":[{"name":"qty","type_name":"INT"}],"row_count":rows,"arrow_sha256":""});
    let mut receipt: EffectReceipt = serde_json::from_value(json!({
        "format":1,"case_hash":"","statements_sha256":"","setup_sha256":"","state_sha256":"","parameters_sha256":"",
        "outcomes":[{"outcome":"done","command":"CREATE SCHEMA"},
                    {"outcome":"done","command":"CREATE TABLE"},
                    {"outcome":"done","command":"INSERT","affected_rows":2}],
        "probes":[{"before":reading(3),"after":reading(5)}]
    })).expect("effect receipt");
    let create = "CREATE TABLE `s1`.`items` USING DELTA AS SELECT `qty` AS `qty` FROM `items` WHERE `qty` > 5";
    let insert = "INSERT INTO `items` (`qty`) SELECT `qty` FROM `s1`.`items`";
    let complete = CountTestCase {
        description: "identity projection",
        create,
        read: insert,
        after: 5,
        count: None,
        expected_exception: true,
    };
    let test_cases = [
        CountTestCase {
            description: "every column and row",
            expected_exception: true,
            ..complete
        },
        CountTestCase {
            description: "plain definition",
            create: "CREATE TABLE `s1`.`items` (`qty` INT) USING DELTA",
            expected_exception: false,
            ..complete
        },
        CountTestCase {
            description: "limited read",
            read: &format!("{insert} LIMIT 1"),
            expected_exception: false,
            ..complete
        },
        CountTestCase {
            description: "omitted column",
            create: &create.replace(" FROM", ", `code` AS `code` FROM"),
            expected_exception: false,
            ..complete
        },
        CountTestCase {
            description: "missing row",
            after: 4,
            expected_exception: false,
            ..complete
        },
        CountTestCase {
            description: "reported zero",
            count: Some(0),
            expected_exception: false,
            ..complete
        },
    ];
    for test_case in test_cases {
        receipt.probes[0].after.row_count = test_case.after;
        receipt.outcomes[1].affected_rows = test_case.count;
        let sql = ["CREATE SCHEMA `s1`", test_case.create, test_case.read].map(str::to_owned);
        let probes = ["SELECT * FROM `items`".to_owned()];
        let accepted = databricks_evidence().count_exception(
            (&sql, &probes),
            &receipt,
            1,
            &ReplayedStatement::Counted(2),
        );
        assert_eq!(
            accepted, test_case.expected_exception,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_returning_when_replayed_then_both_rows_and_state_must_match() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path();
    let cases = root.join("cases");
    std::fs::create_dir_all(cases.join("translation")).expect("translation directory");
    std::fs::write(
        cases.join("translation/change.toml"),
        r#"
category = "effect"
construct = "dd.test.change"
session_profile = "bigquery-default-v1"
[[case]]
id = "e001"
description = "Return twice the updated value."
columns = []
rows = []
setup = ["CREATE TABLE t (a INT)", "INSERT INTO t VALUES (1)"]
tags = ["effect"]
[case.effect]
statements = ["UPDATE t SET a = a + 1 RETURNING a * 2 AS a2"]
returning = true
state = [{ table = "t" }]
"#,
    )
    .expect("case file");
    let policy = load_policy(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../sqlbabel-policy/policy-duckdb-databricks.toml"),
    )
    .expect("policy");
    let cases = load_cases(&cases, &policy).expect("source case");
    let target = databricks_evidence();
    let query = TargetQuery("BEGIN ATOMIC UPDATE t SET a = a + 1; SELECT a * 2 AS a2 FROM t; END");
    let case = &cases[0];
    let request = target
        .effect_pending(case, &query, "v2.0.0")
        .expect("pending");
    assert!(request.effect.expect("effect").returning);
    let reading = |name: &str, value: &str| json!({"columns":[{"name":name,"type_name":"INT","type_text":"INT"}],"rows":[[value]],"row_count":1});
    let test_cases = [
        ReturningTestCase {
            description: "both observations match",
            returned: "4",
            after: "2",
            expected_verdict: "passed",
            expected_reason: "",
        },
        ReturningTestCase {
            description: "only the table matches",
            returned: "3",
            after: "2",
            expected_verdict: "failed",
            expected_reason: "returned rows",
        },
        ReturningTestCase {
            description: "only returned rows match",
            returned: "4",
            after: "3",
            expected_verdict: "failed",
            expected_reason: "probe 1 after",
        },
    ];
    for test_case in test_cases {
        let (returned, after) = (test_case.returned, test_case.after);
        let run = root.join(format!("{returned}-{after}"));
        let (pending, results) = (run.join("pending"), run.join("results"));
        write_reverse_pending(&cases, (target, &query), (&results, &pending), "v2.0.0")
            .expect("pending");
        let journal = run.join("journal.jsonl");
        let line = json!({
            "key": case.reference, "construct": case.construct, "kind": "effect",
            "case_hash": "recording-tool-hash", "sql_sha256": content_sha256(query.0.as_bytes()),
            "statement_id_sha256": "ab", "recorded_at": "2026-12-16T12:00:00Z",
            "state": "SUCCEEDED", "connector": "databricks-sql-connector 4.2.5",
            "effect": {"case_hash": request.case_hash,
                "names": {"home_catalog":"workspace", "schema":"sqb_e2_r1_a0001", "created":{}},
                "statements":[{"state":"SUCCEEDED", "command":"BEGIN", "returned":reading("a2", returned)}],
                "before":[reading("a", "1")], "after":[reading("a", after)]}
        });
        std::fs::write(&journal, line.to_string()).expect("journal");
        let summary =
            import_databricks_journal(&[journal], (&pending, &results), "2026.48").expect("import");
        assert!(
            summary.not_recordable.is_empty(),
            "{:?}",
            summary.not_recordable
        );
        let judged = target
            .judge_effect(case, (&results, None), &policy, &query)
            .expect("verdict");
        let actual = json!(judged.verdict);
        assert_eq!(
            actual["verdict"], test_case.expected_verdict,
            "{}: {actual}",
            test_case.description
        );
        assert!(
            actual["reason"]
                .as_str()
                .unwrap_or_default()
                .contains(test_case.expected_reason),
            "{}: {actual}",
            test_case.description
        );
    }
}

#[test]
fn given_a_recording_when_replayed_then_rows_target_and_sql_must_match() {
    let test_cases = [
        ReverseTestCase {
            description: "same query and rows",
            source: "SELECT 42::BIGINT AS r",
            converted: "SELECT CAST(42 AS BIGINT) AS r",
            recording: ("databricks", "BIGINT"),
            expected_wrong_target: false,
            expected_verdict: "passed",
        },
        ReverseTestCase {
            description: "new conversion needs a recording",
            source: "SELECT 42::BIGINT AS r",
            converted: "SELECT 43 AS r",
            recording: ("databricks", "BIGINT"),
            expected_wrong_target: false,
            expected_verdict: "pending",
        },
        ReverseTestCase {
            description: "different source rows fail",
            source: "SELECT 43::BIGINT AS r",
            converted: "SELECT CAST(42 AS BIGINT) AS r",
            recording: ("databricks", "BIGINT"),
            expected_wrong_target: false,
            expected_verdict: "failed",
        },
        ReverseTestCase {
            description: "another target under the right key fails",
            source: "SELECT 42::BIGINT AS r",
            converted: "SELECT CAST(42 AS BIGINT) AS r",
            recording: ("bigquery", "INT64"),
            expected_wrong_target: true,
            expected_verdict: "failed",
        },
    ];
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path();
    let cases = root.join("cases");
    std::fs::create_dir_all(cases.join("translation")).expect("translation directory");
    std::fs::write(
        cases.join("translation/one.toml"),
        r#"
category = "translation"
construct = "dd.test.one"
session_profile = "bigquery-default-v1"
[[case]]
id = "t001"
description = "Read an integer."
columns = [{ name = "x1", type = "BIGINT" }]
rows = [["42"]]
query = "SELECT x1 AS r FROM input"
order = "ordered"
tags = ["type-combination"]
"#,
    )
    .expect("case file");
    let policy = load_policy(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../sqlbabel-policy/policy-duckdb-databricks.toml"),
    )
    .expect("reverse policy");
    let mut cases = load_cases(&cases, &policy).expect("source case");
    let target = databricks_evidence();
    let (pending, results) = (root.join("pending"), root.join("results"));
    let query = TargetQuery("SELECT CAST(42 AS BIGINT) AS r");
    write_reverse_pending(&cases, (target, &query), (&results, &pending), "v2.0.0")
        .expect("pending");
    let journal = root.join("journal.jsonl");
    let line = json!({
        "key": cases[0].reference, "construct": "dd.test.one", "kind": "translation",
        "case_hash": "recording-tool-hash", "sql_sha256": content_sha256(query.0.as_bytes()),
        "statement_id_sha256": "ab", "recorded_at": "2026-12-16T12:00:00Z",
        "state": "SUCCEEDED", "columns": [{"name":"r", "type_name":"BIGINT", "type_text":"BIGINT"}],
        "rows": [["42"]], "row_count": 1, "truncated": false
    });
    std::fs::write(&journal, line.to_string()).expect("journal");
    import_databricks_journal(&[journal], (&pending, &results), "2026.48").expect("import");
    let verify = |cases: &[_], converter: &TargetQuery| {
        verify_reverse_cases(
            target,
            VerifyInputs {
                cases,
                results: &results,
                policy: &policy,
                converter,
                claims: &[],
                failure_modes: &BTreeMap::new(),
                audit_results: None,
                session_defaults: None,
                replay_cache: None,
            },
        )
        .expect("verify")
        .cases
        .remove(0)
    };
    let key = content_sha256(
        format!(
            "sqlbabel-reverse/databricks/1\n{}\n{}",
            cases[0].reference, query.0
        )
        .as_bytes(),
    );
    let path = results.join(format!("{key}.json"));
    let mut metadata: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("target recording")).expect("metadata");
    for test_case in test_cases {
        metadata["source_dialect"] = json!(test_case.recording.0);
        metadata["columns"][0]["type_name"] = json!(test_case.recording.1);
        std::fs::write(&path, metadata.to_string()).expect("recorded target");
        cases[0].source_sql = test_case.source.to_owned();
        let verdict = verify(&cases, &TargetQuery(test_case.converted)).verdict;
        let actual = json!(verdict);
        assert_eq!(
            actual["reason"] == "the recording is BigQuery's, not Databricks's",
            test_case.expected_wrong_target,
            "{}: {verdict:?}",
            test_case.description
        );
        assert_eq!(
            actual["verdict"], test_case.expected_verdict,
            "{}: {verdict:?}",
            test_case.description
        );
    }
    for (ty, other, sql) in [
        (
            "FLOAT",
            "DOUBLE",
            "SELECT 1F AS r UNION ALL SELECT -0F UNION ALL SELECT NULL",
        ),
        (
            "DOUBLE",
            "FLOAT",
            "SELECT 1D AS r UNION ALL SELECT -0D UNION ALL SELECT NULL",
        ),
    ] {
        let floats = TargetQuery(sql);
        write_reverse_pending(&cases, (target, &floats), (&results, &pending), "v2.0.0")
            .expect("float pending");
        let mut float_line = line.clone();
        float_line["sql_sha256"] = json!(content_sha256(sql.as_bytes()));
        float_line["columns"][0] = json!({"name":"r", "type_name":ty, "type_text":ty});
        float_line["rows"] = json!([["1.0"], ["-0.0"], [null]]);
        float_line["row_count"] = json!(3);
        let journal = root.join(format!("{ty}.jsonl"));
        std::fs::write(&journal, float_line.to_string()).expect("float journal");
        import_databricks_journal(&[journal], (&pending, &results), "2026.48")
            .expect("float import");
        for (source, first, zero, equal) in [
            (ty, "1", "-0.0", true),
            (ty, "1.00000011920928955078125", "-0.0", false),
            (ty, "1", "0.0", false),
            (other, "1", "-0.0", false),
        ] {
            cases[0].source_sql = format!(
                "SELECT '{first}'::{source} AS r UNION ALL SELECT '{zero}'::{source} UNION ALL SELECT NULL::{source}"
            );
            let verdict = json!(verify(&cases, &floats).verdict);
            assert_eq!(verdict["verdict"] == "passed", equal, "{verdict}");
            assert_eq!(
                verdict["reason"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("no declared type equality"),
                source != ty,
                "{verdict}"
            );
        }
    }
    let clock = TargetQuery(
        "SELECT CAST('00:00:00' AS TIME(6)) AS r UNION ALL SELECT CAST('23:59:59.999999' AS TIME(6)) UNION ALL SELECT NULL",
    );
    write_reverse_pending(&cases, (target, &clock), (&results, &pending), "v2.0.0")
        .expect("clock pending");
    let mut clock_line = line.clone();
    clock_line["sql_sha256"] = json!(content_sha256(clock.0.as_bytes()));
    clock_line["columns"][0] = json!({"name":"r", "type_name":"TIME", "type_text":"TIME(6)"});
    clock_line["rows"] = json!([["00:00:00"], ["23:59:59.999999"], [null]]);
    clock_line["row_count"] = json!(3);
    let journal = root.join("clock.jsonl");
    std::fs::write(&journal, clock_line.to_string()).expect("clock journal");
    import_databricks_journal(&[journal], (&pending, &results), "2026.48").expect("clock import");
    for (first, expected) in [("00:00:00", "passed"), ("00:00:00.000001", "failed")] {
        cases[0].source_sql = format!(
            "SELECT TIME '{first}' AS r UNION ALL SELECT TIME '23:59:59.999999' UNION ALL SELECT NULL::TIME"
        );
        let verdict = verify(&cases, &clock).verdict;
        assert_eq!(json!(verdict)["verdict"], expected, "{verdict:?}");
    }
    let array_query = TargetQuery("SELECT ARRAY(42L, NULL, 7L) AS r");
    write_reverse_pending(
        &cases,
        (target, &array_query),
        (&results, &pending),
        "v2.0.0",
    )
    .expect("array pending");
    let mut array_line = line;
    array_line["sql_sha256"] = json!(content_sha256(array_query.0.as_bytes()));
    array_line["columns"][0]["type_name"] = json!("ARRAY");
    array_line["columns"][0]["type_text"] = json!("ARRAY<BIGINT>");
    array_line["rows"] = json!([[r#"["42",null,"7"]"#]]);
    let journal = root.join("array.jsonl");
    std::fs::write(&journal, array_line.to_string()).expect("array journal");
    import_databricks_journal(&[journal], (&pending, &results), "2026.48").expect("array import");
    for (source, expected) in [
        ("SELECT [42,NULL,7]::BIGINT[] AS r", "passed"),
        ("SELECT [42,7,NULL]::BIGINT[] AS r", "failed"),
        ("SELECT [42,NULL,7]::INTEGER[] AS r", "failed"),
        ("SELECT '[42,null,7]' AS r", "failed"),
    ] {
        cases[0].source_sql = source.to_owned();
        let verdict = verify(&cases, &array_query).verdict;
        assert_eq!(json!(verdict)["verdict"], expected, "{source}: {verdict:?}");
    }
    let pairs = TargetQuery(
        "SELECT ARRAY(NAMED_STRUCT('k', 7, 'v', CAST(NULL AS STRING)), NULL) AS r UNION ALL SELECT ARRAY() UNION ALL SELECT NULL",
    );
    write_reverse_pending(&cases, (target, &pairs), (&results, &pending), "v2.0.0")
        .expect("pairs pending");
    let mut pair_line = array_line.clone();
    pair_line["sql_sha256"] = json!(content_sha256(pairs.0.as_bytes()));
    pair_line["columns"][0]["type_text"] = json!("ARRAY<STRUCT<k: INT NOT NULL, v: STRING>>");
    pair_line["rows"] = json!([[r#"[{"k":"7","v":null},null]"#], ["[]"], [null]]);
    pair_line["row_count"] = json!(3);
    let journal = root.join("pairs.jsonl");
    std::fs::write(&journal, pair_line.to_string()).expect("pairs journal");
    import_databricks_journal(&[journal], (&pending, &results), "2026.48").expect("pairs import");
    for (key, second, middle, expected) in [
        ("k", "NULL", "[]", "passed"),
        ("other", "NULL", "[]", "failed"),
        ("k", "{'k': NULL, 'v': NULL}", "[]", "failed"),
        ("k", "NULL", "NULL", "failed"),
    ] {
        cases[0].source_sql = format!(
            "SELECT [{{'{key}': 7, 'v': NULL::VARCHAR}}, {second}] AS r UNION ALL SELECT {middle} UNION ALL SELECT NULL"
        );
        let verdict = verify(&cases, &pairs).verdict;
        assert_eq!(json!(verdict)["verdict"], expected, "{verdict:?}");
    }
    let record = TargetQuery(
        "SELECT NAMED_STRUCT('z', CAST(4.2 AS DECIMAL(2,1)), 'a', CAST(NULL AS STRING)) AS r",
    );
    write_reverse_pending(&cases, (target, &record), (&results, &pending), "v2.0.0")
        .expect("record pending");
    let mut record_line = array_line;
    record_line["sql_sha256"] = json!(content_sha256(record.0.as_bytes()));
    record_line["columns"][0]["type_name"] = json!("STRUCT");
    record_line["columns"][0]["type_text"] = json!("STRUCT<z: DECIMAL(2,1) NOT NULL, a: STRING>");
    record_line["rows"] = json!([[r#"{"a":null,"z":"4.2"}"#]]);
    let journal = root.join("record.jsonl");
    std::fs::write(&journal, record_line.to_string()).expect("record journal");
    import_databricks_journal(&[journal], (&pending, &results), "2026.48").expect("record import");
    for (source, expected) in [
        ("SELECT {'z':4.2,'a':NULL::VARCHAR} AS r", "passed"),
        ("SELECT {'a':4.2,'z':NULL::VARCHAR} AS r", "failed"),
        ("SELECT {'z':4.20,'a':NULL::VARCHAR} AS r", "failed"),
        ("SELECT {'z':4.2,'a':'null'} AS r", "failed"),
    ] {
        cases[0].source_sql = source.to_owned();
        let verdict = verify(&cases, &record).verdict;
        assert_eq!(json!(verdict)["verdict"], expected, "{source}: {verdict:?}");
    }
    let doubles =
        TargetQuery("SELECT NAMED_STRUCT('x', 1D, 'y', -0D, 'z', CAST(NULL AS DOUBLE)) AS r");
    write_reverse_pending(&cases, (target, &doubles), (&results, &pending), "v2.0.0")
        .expect("double pending");
    record_line["sql_sha256"] = json!(content_sha256(doubles.0.as_bytes()));
    record_line["columns"][0]["type_text"] = json!("STRUCT<x: DOUBLE, y: DOUBLE, z: DOUBLE>");
    record_line["rows"] = json!([[r#"{"x":"1.0","y":"-0.0","z":null}"#]]);
    let journal = root.join("double.jsonl");
    std::fs::write(&journal, record_line.to_string()).expect("double journal");
    import_databricks_journal(&[journal], (&pending, &results), "2026.48").expect("double import");
    for (source, expected) in [
        ("SELECT {'x':1e0,'y':-0e0,'z':NULL::DOUBLE} AS r", "passed"),
        (
            "SELECT {'x':1.0000000000000002e0,'y':-0e0,'z':NULL::DOUBLE} AS r",
            "failed",
        ),
        ("SELECT {'x':2e0,'y':-0e0,'z':NULL::DOUBLE} AS r", "failed"),
        ("SELECT {'x':1e0,'y':NULL::DOUBLE,'z':-0e0} AS r", "failed"),
        ("SELECT {'x':1e0,'z':-0e0,'y':NULL::DOUBLE} AS r", "failed"),
    ] {
        cases[0].source_sql = source.to_owned();
        let verdict = verify(&cases, &doubles).verdict;
        assert_eq!(json!(verdict)["verdict"], expected, "{source}: {verdict:?}");
    }
    let empty = TargetQuery("SELECT CAST(ARRAY() AS ARRAY<INT>)[0] AS r");
    write_reverse_pending(&cases, (target, &empty), (&results, &pending), "v2.0.0")
        .expect("empty pending");
    let message = "[INVALID_ARRAY_INDEX] The index 0 is out of bounds. The array has 0 elements. SQLSTATE: 22003";
    let failure = json!({
        "key": cases[0].reference, "construct": "dd.test.one", "kind": "translation",
        "case_hash": "recording-tool-hash", "sql_sha256": content_sha256(empty.0.as_bytes()),
        "statement_id_sha256": "ab", "recorded_at": "2026-12-16T12:00:00Z",
        "state": "FAILED", "error": {"error_code":"BAD_REQUEST", "message":message}
    });
    let journal = root.join("empty.jsonl");
    std::fs::write(&journal, failure.to_string()).expect("empty journal");
    import_databricks_journal(&[journal], (&pending, &results), "2026.48").expect("empty import");
    cases[0].source_sql = "SELECT list_reduce([]::INT[], lambda a,b: a+b) AS r".to_owned();
    let check = verify(&cases, &empty).error_check;
    assert!(
        matches!(check, Some(ErrorCheck::Agrees { .. })),
        "{check:?}"
    );
    for source in [
        "SELECT error('Cannot perform list_reduce on an empty input list') AS r",
        "SELECT CAST('bad' AS INTEGER) AS r",
    ] {
        cases[0].source_sql = source.to_owned();
        let check = verify(&cases, &empty).error_check;
        assert!(
            matches!(check, Some(ErrorCheck::KindMismatch { .. })),
            "{check:?}"
        );
    }
}
