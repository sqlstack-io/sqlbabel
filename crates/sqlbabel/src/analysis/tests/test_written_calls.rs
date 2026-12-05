use sqlbabel_evidence::cases::main::load_cases::load_cases;
use sqlbabel_evidence::verify::types::CaseConverter;
use sqlbabel_parse::databricks::parse::main::parse::parse as parse_databricks;
use sqlbabel_parse::sqlite::parse::main::parse::parse as parse_sqlite;
use sqlbabel_policy::policy::main::load_policy::load_policy;
use sqlbabel_policy::policy::models::EvidenceDialect;
use sqlbabel_syntax::{Expression, Parsed};

use crate::analysis::models::PipelineConverter;
use crate::analysis::tests::test_types::WrittenCallsTestCase;

/// The function and aggregate call nodes in the serialized `tree`, counted without the tree walk the converter uses.
fn call_nodes(tree: &serde_json::Value) -> usize {
    match tree {
        serde_json::Value::Object(fields) => fields
            .iter()
            .map(|(key, value)| {
                let own = usize::from(
                    matches!(key.as_str(), "function" | "aggregate_function") && value.is_object(),
                );
                own + call_nodes(value)
            })
            .sum(),
        serde_json::Value::Array(items) => items.iter().map(call_nodes).sum(),
        _ => 0,
    }
}

/// The call nodes of the one statement `parsed` holds whole, or none.
fn statement_call_nodes<E>(parsed: Result<Parsed, E>) -> usize {
    let Some(parsed) = parsed.ok().filter(|parsed| parsed.gaps.is_empty()) else {
        return 0;
    };
    match parsed.statements.as_slice() {
        [statement] => call_nodes(&serde_json::to_value::<&Expression>(statement).expect("the tree serializes")),
        _ => 0,
    }
}

#[test]
fn given_the_replay_corpus_when_recording_calls_as_written_then_every_call_node_is_recorded_once() {
    let test_cases = [
        WrittenCallsTestCase {
            description: "SQLite: calls in lambdas, windows, subqueries and nested calls are all recorded",
            evidence_root: "SQLBABEL_EVIDENCE_ROOT_SQLITE",
            dialect: "sqlite",
        },
        WrittenCallsTestCase {
            description: "Databricks: calls in lambdas, windows, subqueries and nested calls are all recorded",
            evidence_root: "SQLBABEL_EVIDENCE_ROOT_DATABRICKS",
            dialect: "databricks",
        },
    ];

    for test_case in test_cases {
        let root = std::env::var_os(test_case.evidence_root)
            .unwrap_or_else(|| panic!("{} names the pinned evidence; make sets it", test_case.evidence_root));
        let policy = load_policy(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../sqlbabel-policy/policy-{}.toml", test_case.dialect)),
        )
        .expect("the policy loads");
        let cases = load_cases(
            &std::path::Path::new(&root).join(format!("convert/{}/cases", test_case.dialect)),
            &policy,
        )
        .expect("the cases load");
        let converter = PipelineConverter::default();
        let mut recorded: usize = 0;
        let mut missed: Vec<String> = Vec::new();
        for case in cases.iter().filter(|case| case.effect.is_none()) {
            let calls = converter.typed_calls(case).len();
            let nodes = match case.source_dialect {
                EvidenceDialect::Sqlite => statement_call_nodes(parse_sqlite(&case.source_sql)),
                _ => statement_call_nodes(parse_databricks(&case.source_sql)),
            };
            recorded += calls;
            if calls != nodes {
                missed.push(format!("{}: {calls} recorded, {nodes} call nodes", case.reference));
            }
        }

        assert!(recorded > 0, "{}: the corpus records calls", test_case.description);
        assert_eq!(missed, Vec::<String>::new(), "{}", test_case.description);
    }
}
