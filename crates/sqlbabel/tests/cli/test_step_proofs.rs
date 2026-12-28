use std::process::Command;

use sqlbabel_blocks::macros::main::all_helper_macros::all_helper_macros;
use sqlbabel_blocks::steps::main::all_steps::all_steps;
use sqlbabel_blocks::steps::main::block_lowering::block_lowering;

use crate::helpers::{convert_outcome, run_convert};
use crate::test_types::{
    ConvertTestCase, MacroProofTestCase, StepProofsTestCase, ThroughDuckdbTestCase,
};

/// ARRAY_SIZE inputs: an array, SQL NULL, JSON null, an empty array, an object and text that looks like an array.
const INPUTS: &str =
    "[\"[1,2,3]\"]\n[null]\n[\"null\"]\n[\"[]\"]\n[\"{\\\"a\\\":[1]}\"]\n[\"\\\"[1]\\\"\"]\n";
const MUTATIONS: &str = "[[mutation]]\nname = \"any length\"\nlowering = \"JSONLength({array})\"\n";
/// A Snowflake query with one ARRAY_SIZE site.
const ARRAY_SIZE_QUERY: &str = "SELECT ARRAY_SIZE(PARSE_JSON('[1,2,3]')) AS n";

const PROVE: &[&str] = &[
    "prove",
    "--step",
    "snowflake.array_size",
    "--writer",
    "clickhouse",
    "--inputs",
    "inputs.jsonl",
    "--mutations",
    "mutations.toml",
    "--out",
    "proof",
];

#[test]
fn given_unfrozen_macros_when_proving_steps_then_each_definition_and_call_are_bound() {
    let test_cases = [MacroProofTestCase {
        description: "every helper outside the frozen list has a proof of its actual definition and call",
        expected_unbound: vec![],
    }];
    let policy: toml::Table = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fensu.toml"),
    )
    .expect("read the reader freeze")
    .parse()
    .expect("parse the reader freeze");
    let frozen = policy["targets"]["rust"]["rule_options"]["XSQ012"]["helper_macro_versions"]
        .as_array()
        .expect("the frozen macro versions");
    for test_case in test_cases {
        let unbound: Vec<&str> = all_helper_macros()
            .into_iter()
            .filter(|helper| {
                !frozen.iter().any(|v| {
                    v.as_str()
                        .is_some_and(|s| s.eq_ignore_ascii_case(helper.name))
                })
            })
            .filter(|helper| {
                !all_steps()
                    .iter()
                    .filter(|step| step.block == helper.name)
                    .filter_map(|step| block_lowering(step.id, &[]))
                    .any(|sql| {
                        sql.rsplit_once(";\n").is_some_and(|(setup, call)| {
                            setup.contains(&(helper.body)())
                                && call.starts_with(&format!("sqlbabel.{}(", helper.name))
                        })
                    })
            })
            .map(|helper| helper.name)
            .collect();
        assert_eq!(
            unbound, test_case.expected_unbound,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_step_proofs_arguments_when_running_then_each_mode_reports_its_outcome() {
    let test_cases = [
        StepProofsTestCase {
            description: "checking evidence with no proof of the registered step",
            arguments: &["--evidence", "."],
            expected_exit: Some(1),
            expected_mention: "clickhouse: snowflake.array_size is neither proven nor refused",
            expected_duckdb: vec![],
        },
        StepProofsTestCase {
            description: "a matching literal projection cannot replace the source variable read",
            arguments: &["--evidence", "unrelated"],
            expected_exit: Some(1),
            expected_mention: "clickhouse: snowflake.catalogue_variable: unbound source catalogue read",
            expected_duckdb: vec![],
        },
        StepProofsTestCase {
            description: "checking without evidence",
            arguments: &[],
            expected_exit: Some(1),
            expected_mention: "name --evidence",
            expected_duckdb: vec![],
        },
        StepProofsTestCase {
            description: "sealing a directory no prover prepared",
            arguments: &["seal", "--dir", ".", "--engine", "ClickHouse 26.1.12.23"],
            expected_exit: Some(1),
            expected_mention: "run.json",
            expected_duckdb: vec![],
        },
        StepProofsTestCase {
            description: "proving for a writer without a lowering of the step",
            arguments: &[
                "prove",
                "--step",
                "snowflake.array_size",
                "--writer",
                "postgres",
                "--inputs",
                "inputs.jsonl",
                "--mutations",
                "mutations.toml",
                "--out",
                "proof",
            ],
            expected_exit: Some(1),
            expected_mention: "postgres has no lowering of snowflake.array_size",
            expected_duckdb: vec![],
        },
        StepProofsTestCase {
            description: "proving over VARIANT text no reader holds, a number DuckDB reprints",
            arguments: &[
                "prove",
                "--step",
                "snowflake.array_size",
                "--writer",
                "clickhouse",
                "--inputs",
                "respelled.jsonl",
                "--mutations",
                "mutations.toml",
                "--out",
                "proof",
            ],
            expected_exit: Some(1),
            expected_mention: "input row 2: array is not VARIANT text as a reader holds it; DuckDB writes it [100000.0]",
            expected_duckdb: vec![],
        },
        StepProofsTestCase {
            description: "proving ARRAY_SIZE for ClickHouse runs one DuckDB version: NULL for SQL NULL, JSON null, objects and text",
            arguments: PROVE,
            expected_exit: Some(0),
            expected_mention: "then sqlbabel step-proofs seal",
            expected_duckdb: vec!["[\"3\"]\n[null]\n[null]\n[\"0\"]\n[null]\n[null]\n".to_owned()],
        },
    ];
    for test_case in test_cases {
        let dir = tempfile::tempdir().expect("temporary directory");
        std::fs::write(dir.path().join("inputs.jsonl"), INPUTS).expect("inputs");
        std::fs::write(dir.path().join("mutations.toml"), MUTATIONS).expect("mutations");
        let variable = dir
            .path()
            .join("unrelated/steps/clickhouse/snowflake.catalogue_variable");
        std::fs::create_dir_all(&variable).expect("variable proof directory");
        let binding = serde_json::json!({
            "source_setup": ["SET local_query = 'SELECT 37'"],
            "source_sql": "SELECT 37",
            "setup": ["SET VARIABLE \"LOCAL_QUERY\" = 'SELECT 37'"],
            "read": "SELECT CAST(37 AS DECIMAL(2,0)) AS \"37\"",
            "writer": "SELECT CAST('37' AS Nullable(Decimal(2, 0))) AS `37`",
            "profile": "clickhouse-utc-v1",
        });
        std::fs::write(
            variable.join("inputs.jsonl"),
            serde_json::json!([binding.to_string()]).to_string(),
        )
        .expect("unrelated read");
        std::fs::write(
            dir.path().join("respelled.jsonl"),
            "[\"[1]\"]\n[\"[1E5]\"]\n",
        )
        .expect("respelled inputs");
        let output = Command::new(env!("CARGO_BIN_EXE_sqlbabel"))
            .arg("step-proofs")
            .args(test_case.arguments)
            .current_dir(dir.path())
            .output()
            .expect("sqlbabel runs");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let duckdb: Vec<String> = std::fs::read_dir(dir.path().join("proof"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("duckdb-"))
            .map(|entry| std::fs::read_to_string(entry.path()).expect("DuckDB's results"))
            .collect();
        assert_eq!(
            (
                output.status.code(),
                text.contains(test_case.expected_mention),
                duckdb
            ),
            (test_case.expected_exit, true, test_case.expected_duckdb),
            "{}: {text}",
            test_case.description
        );
    }
}

#[test]
fn given_placed_steps_when_writing_then_the_writer_gets_the_helpers_it_needs() {
    let sql = "SELECT TO_DATE('31536000000000') AS d, TRY_TO_DATE('31536000000000000') AS t";
    let test_cases = [
        ConvertTestCase {
            description: "Databricks recognizes the original JSON helper chain beside a placed array step",
            sql: "WITH input AS (SELECT 7 AS x) SELECT MAP_ENTRIES(MAP_CONSTRUCT('a', x)) AS one, ARRAY_SIZE(MAP_ENTRIES(MAP_CONSTRUCT('a', 1))) AS n FROM input",
            flags: &["--target", "databricks"],
            mention: "converted",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "Databricks lowers both date macros",
            sql,
            flags: &["--target", "databricks"],
            mention: "converted",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "BigQuery lowers both date macros",
            sql,
            flags: &["--target", "bigquery"],
            mention: "converted",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "ClickHouse lowers both date macros",
            sql,
            flags: &["--target", "clickhouse"],
            mention: "converted",
            expected_outcome: convert_outcome(0, true),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            run_convert(test_case.sql, test_case.flags, test_case.mention),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_step_site_when_converting_through_duckdb_then_only_the_writer_sees_the_step_call() {
    let test_cases = [
        ThroughDuckdbTestCase {
            description: "the sign stays outside the two-digit cast in a closed immediate read",
            query: "EXECUTE IMMEDIATE 'SELECT -23'",
            target: "bigquery",
            expected_stdout: "SELECT -CAST((23) AS NUMERIC) AS `-23`",
            expected_mention: "converted",
        },
        ThroughDuckdbTestCase {
            description: "a wider integer leaves the whole projection outside the bounded cast proof",
            query: "SELECT 9 AS a, -99 AS b, 100 AS c",
            target: "bigquery",
            expected_stdout: "SELECT NUMERIC '9' AS A, NUMERIC '-99' AS B, NUMERIC '100' AS C",
            expected_mention: "converted",
        },
        ThroughDuckdbTestCase {
            description: "the two t.x columns in separate scopes keep their own scales",
            query: "SELECT (SELECT t.x + 3 FROM (SELECT CAST(1 AS NUMBER(2,0)) AS x) t) AS a, (SELECT t.x + 3 FROM (SELECT CAST(1.5 AS NUMBER(3,1)) AS x) t) AS b",
            target: "bigquery",
            expected_stdout: "SELECT (SELECT CAST(ROUND(CAST((T.X) AS BIGNUMERIC) + CAST((NUMERIC '3') AS BIGNUMERIC), 0) AS NUMERIC) FROM (SELECT NUMERIC '1' AS X) AS T) AS A, (SELECT CAST(ROUND(CAST((T.X) AS BIGNUMERIC) + CAST((NUMERIC '3') AS BIGNUMERIC), 1) AS NUMERIC) FROM (SELECT NUMERIC '1.5' AS X) AS T) AS B",
            expected_mention: "converted",
        },
        ThroughDuckdbTestCase {
            description: "BigQuery needs the submicrosecond guard typed as DATETIME before casting the CASE to TIMESTAMP",
            query: "SELECT CONVERT_TIMEZONE('UTC', t) AS z, n + 1 AS v FROM (SELECT '2024-01-15 10:00:00'::TIMESTAMP_NTZ(9) AS t, 1 AS n) AS src",
            target: "bigquery",
            expected_stdout: "SELECT CAST(CASE WHEN MOD(UNIX_MICROS(TIMESTAMP(SRC.T)) * 1000, 1000) != 0 THEN DATETIME(CAST(ERROR('timestamp_tz_submicro#5d7112008bf0: a zoned timestamp keeps nanoseconds DuckDB cannot hold') AS TIMESTAMP)) ELSE SRC.T END AS TIMESTAMP) AS Z, CAST(ROUND(CAST((SRC.N) AS BIGNUMERIC) + CAST((NUMERIC '1') AS BIGNUMERIC), 0) AS NUMERIC) AS V FROM (SELECT DATETIME '2024-01-15 10:00:00' AS T, NUMERIC '1' AS N) AS SRC",
            expected_mention: "converted",
        },
        ThroughDuckdbTestCase {
            description: "the DuckDB output is the block's SQL, byte for byte, with no marker or step call",
            query: ARRAY_SIZE_QUERY,
            target: "duckdb",
            expected_stdout: "SELECT list_transform([json('[1,2,3]')], lambda a: (CASE WHEN json_type(a) = 'ARRAY' THEN CAST(json_array_length(a) AS DECIMAL(9,0)) END))[1] AS \"N\"",
            expected_mention: "converted",
        },
        ThroughDuckdbTestCase {
            description: "ClickHouse lowers the step over its operand instead of converting the block's lambda, then stops at the JSON literal",
            query: ARRAY_SIZE_QUERY,
            target: "clickhouse",
            expected_stdout: "",
            expected_mention: "duckdb -> clickhouse: SQLBabel can't convert JSON yet",
        },
        ThroughDuckdbTestCase {
            description: "BigQuery lowers the step over its operand as its proof ran, instead of converting the block's lambda",
            query: ARRAY_SIZE_QUERY,
            target: "bigquery",
            expected_stdout: "SELECT CAST(ARRAY_LENGTH(JSON_QUERY_ARRAY(PARSE_JSON(('[1,2,3]'), wide_number_mode => 'round'))) AS NUMERIC) AS N",
            expected_mention: "converted",
        },
        ThroughDuckdbTestCase {
            description: "Databricks writes a VARIANT output column the same through the output step's call as through its helper",
            query: "SELECT MAP_ENTRIES(MAP_CONSTRUCT('a', 7)) AS one",
            target: "databricks",
            expected_stdout: "SELECT TO_JSON(MAP_ENTRIES(MAP('a', CAST(CAST(CAST('7' AS INT) AS DECIMAL(1,0)) AS DECIMAL(38,0)))), MAP('ignoreNullFields', 'false')) AS `ONE`",
            expected_mention: "converted",
        },
        ThroughDuckdbTestCase {
            description: "a literal spelling step markers beside a real site keeps its text",
            query: "SELECT ARRAY_SIZE(PARSE_JSON('[1]')) AS a, '\u{E000}s0\u{E001}x\u{E000}/s0\u{E001}' AS t",
            target: "duckdb",
            expected_stdout: "SELECT list_transform([json('[1]')], lambda a: (CASE WHEN json_type(a) = 'ARRAY' THEN CAST(json_array_length(a) AS DECIMAL(9,0)) END))[1] AS \"A\", '\u{E000}s0\u{E001}x\u{E000}/s0\u{E001}' AS \"T\"",
            expected_mention: "converted",
        },
        ThroughDuckdbTestCase {
            description: "a literal holding a marker delimiter with no step converts",
            query: "SELECT '\u{E000}ab' = '\u{E000}ab' AS r",
            target: "duckdb",
            expected_stdout: "SELECT ('\u{E000}ab' = '\u{E000}ab') AS \"R\"",
            expected_mention: "converted",
        },
    ];
    for test_case in test_cases {
        let dir = tempfile::tempdir().expect("temporary directory");
        std::fs::write(dir.path().join("q.sql"), test_case.query).expect("query");
        let output = Command::new(env!("CARGO_BIN_EXE_sqlbabel"))
            .args(["convert", "--dialect", "snowflake", "--target"])
            .args([test_case.target, "--compact", "q.sql"])
            .current_dir(dir.path())
            .output()
            .expect("sqlbabel runs");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            (
                String::from_utf8_lossy(&output.stdout).trim(),
                stderr.contains(test_case.expected_mention),
            ),
            (test_case.expected_stdout, true),
            "{}: {stderr}",
            test_case.description
        );
    }
}
