use crate::helpers::{
    environment_fault_statement, pending_flags, pending_hashes, redate_one_recording,
    replay_cache_runs, run_on_repository_cases, translation_statements, truncate_cache,
    unchanged_evidence,
};
use crate::test_types::{
    CommandOutcome, CommandTestCase, EnvironmentFaultTestCase, PendingFlagsTestCase,
    PendingHashesTestCase, ReplayCacheOutcome, ReplayCacheTestCase, TranslationStatementTestCase,
};

#[test]
fn given_repository_policy_and_cases_when_running_evidence_commands_then_they_load_and_report() {
    let test_cases = [
        CommandTestCase {
            description: "pending writes pending case files",
            arguments: &["pending"],
            mention: "pending case files in",
            expected_outcome: CommandOutcome {
                exit_code: Some(0),
                wrote_pending_files: true,
                stderr_mentions: true,
            },
        },
        CommandTestCase {
            description: "verify validates the policy and cases and reports every case pending",
            arguments: &["verify"],
            mention: " unproven, 0 failed",
            expected_outcome: CommandOutcome {
                exit_code: Some(0),
                wrote_pending_files: false,
                stderr_mentions: true,
            },
        },
        CommandTestCase {
            description: "with every case pending, no case reaches a declared divergence, so requiring them fails",
            arguments: &["verify", "--require-divergences"],
            mention: "no recorded case relies on or expects the snowflake divergences",
            expected_outcome: CommandOutcome {
                exit_code: Some(1),
                wrote_pending_files: false,
                stderr_mentions: true,
            },
        },
        CommandTestCase {
            description: "an audit sample with nothing recorded writes nothing",
            arguments: &["audit", "--sample", "50%", "--seed", "7"],
            mention: "sampled 0 recorded cases",
            expected_outcome: CommandOutcome {
                exit_code: Some(0),
                wrote_pending_files: false,
                stderr_mentions: true,
            },
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            run_on_repository_cases(test_case.arguments, test_case.mention),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_cases_declaring_errors_when_writing_pending_then_only_their_files_carry_the_flag() {
    let test_cases = [PendingFlagsTestCase {
        description: "compile_error marks only the declaring case, expected_error only the case \
                      tagged error, and a plain case carries neither",
        expected_flags: vec![
            ("relational/aliases.toml#plain_alias".to_owned(), None, None),
            (
                "relational/aliases.toml#reserved_alias".to_owned(),
                Some(true),
                None,
            ),
            (
                "relational/aliases.toml#zero_divisor".to_owned(),
                None,
                Some(true),
            ),
        ],
    }];
    for test_case in test_cases {
        assert_eq!(
            pending_flags(),
            test_case.expected_flags,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_cases_sharing_a_hash_when_listing_hashes_then_every_case_keeps_its_own_entry() {
    let test_cases = [PendingHashesTestCase {
        description: "a copy of a case under another id shares its pending file, yet both are listed",
        expected_outcome: (
            vec![
                "relational/aliases.toml#plain_alias",
                "relational/aliases.toml#reserved_alias",
                "relational/aliases.toml#zero_divisor",
                "relational/copies.toml#plain_copy",
                "relational/copies.toml#reserved_alias",
                "relational/copies.toml#zero_divisor",
            ],
            true,
            3,
        ),
    }];
    for test_case in test_cases {
        let (entries, pending) = pending_hashes();
        let hash = |reference: &str| {
            entries
                .iter()
                .find(|(listed, _)| listed == reference)
                .map(|(_, hash)| hash.clone())
        };
        let shared = hash("relational/aliases.toml#plain_alias")
            == hash("relational/copies.toml#plain_copy");
        let references: Vec<&str> = entries
            .iter()
            .map(|(reference, _)| reference.as_str())
            .collect();
        assert_eq!(
            (references, shared, pending),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_recorded_error_answering_the_environment_when_verify_writes_translation_statements_then_the_statement_carries_the_fault()
 {
    let test_cases = [EnvironmentFaultTestCase {
        description: "an error the warehouse's environment caused proves nothing about the translation",
        reason: "the warehouse has not enabled a feature the case uses",
        expected_outcome: "unproven",
        expected_fault: "the warehouse has not enabled a feature the case uses",
    }];
    for test_case in test_cases {
        let statement = environment_fault_statement(test_case.reason);
        assert_eq!(
            (&statement["outcome"], &statement["environment_fault"]),
            (
                &serde_json::Value::from(test_case.expected_outcome),
                &serde_json::Value::from(test_case.expected_fault)
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_recorded_cases_when_verify_writes_translation_statements_then_each_outcome_names_its_constructs()
 {
    let statements = translation_statements();
    let find = |id: &str| {
        statements
            .iter()
            .find(|statement| {
                statement["reference"]
                    .as_str()
                    .is_some_and(|reference| reference.ends_with(&format!(".toml#{id}")))
            })
            .cloned()
            .unwrap_or_else(|| panic!("{id} written"))
    };
    let strings = |value: &serde_json::Value| -> Vec<String> {
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect()
    };
    let test_cases = [
        TranslationStatementTestCase {
            description: "matching rows",
            id: "any_value_all_null",
            expected_outcome: "matching",
            expected_codes: &[],
            expected_refused: &[],
            expected_use: "fn:ANY_VALUE",
        },
        TranslationStatementTestCase {
            description: "both raised the same kind of error",
            id: "object_agg_duplicate_key",
            expected_outcome: "matching_error",
            expected_codes: &[],
            expected_refused: &[],
            expected_use: "fn:OBJECT_AGG",
        },
        TranslationStatementTestCase {
            description: "a declared divergence's guard raised",
            id: "any_value_signed_zeros",
            expected_outcome: "declared_divergence",
            expected_codes: &["divergence:any_value_float_zero"],
            expected_refused: &["fn:ANY_VALUE"],
            expected_use: "fn:ANY_VALUE",
        },
        TranslationStatementTestCase {
            description: "refused for one construct",
            id: "order_observed_flatten_index",
            expected_outcome: "refused",
            expected_codes: &["SBL0003"],
            expected_refused: &["fn:ARRAY_AGG"],
            expected_use: "fn:FLATTEN",
        },
        TranslationStatementTestCase {
            description: "a rejected window frame retains the refusing construct",
            id: "count_if_window_frames",
            expected_outcome: "matching_rejection",
            expected_codes: &["SBL0003"],
            expected_refused: &["fn:COUNT_IF"],
            expected_use: "node:window_function",
        },
        TranslationStatementTestCase {
            description: "ORDER BY resolves a quoted mixed-case alias",
            id: "quoted_mixed_case_alias",
            expected_outcome: "matching",
            expected_codes: &[],
            expected_refused: &[],
            expected_use: "clause:order_by",
        },
        TranslationStatementTestCase {
            description: "refused as a whole statement",
            id: "scalar_numeric",
            expected_outcome: "refused",
            expected_codes: &["SBL0003"],
            expected_refused: &["statement"],
            expected_use: "clause:order_by",
        },
        TranslationStatementTestCase {
            description: "ORDER BY reads the aggregate alias while GROUP BY reads the input",
            id: "order_by_aggregate_alias_shadows_grouped_column",
            expected_outcome: "matching",
            expected_codes: &[],
            expected_refused: &[],
            expected_use: "clause:group_by",
        },
        TranslationStatementTestCase {
            description: "a plain call keeps its shape",
            id: "count_if_comparison",
            expected_outcome: "matching",
            expected_codes: &[],
            expected_refused: &[],
            expected_use: "call:COUNT_IF",
        },
        TranslationStatementTestCase {
            description: "a call over a window keeps its shape",
            id: "count_if_window",
            expected_outcome: "matching",
            expected_codes: &[],
            expected_refused: &[],
            expected_use: "call_over:COUNT_IF",
        },
    ];
    for test_case in test_cases {
        let statement = find(test_case.id);

        assert_eq!(
            statement["outcome"], test_case.expected_outcome,
            "{}",
            test_case.description
        );
        assert_eq!(
            strings(&statement["codes"]),
            test_case.expected_codes,
            "{}",
            test_case.description
        );
        assert_eq!(
            strings(&statement["refused"]),
            test_case.expected_refused,
            "{}",
            test_case.description
        );
        assert!(
            strings(&statement["constructs"])
                .iter()
                .any(|key| key == test_case.expected_use),
            "{}: {statement}",
            test_case.description
        );
    }
    let aggregates = statements
        .iter()
        .filter(|statement| {
            statement["reference"]
                .as_str()
                .is_some_and(|reference| reference.starts_with("aggregate/"))
        })
        .count();
    assert_eq!(aggregates, 66);
}

#[test]
fn given_a_replay_cache_when_verifying_again_then_only_cases_whose_inputs_changed_replay() {
    let test_cases = [
        ReplayCacheTestCase {
            description: "an unchanged rerun reuses every judgement and prints the same report",
            second_scope: "",
            between_runs: unchanged_evidence,
            expected_outcome: ReplayCacheOutcome {
                first_reused: 0,
                second_replayed: 0,
                second_reused_any: true,
                same_report: true,
            },
        },
        ReplayCacheTestCase {
            description: "a cache written under another scope is not reused",
            second_scope: "another engine",
            between_runs: unchanged_evidence,
            expected_outcome: ReplayCacheOutcome {
                first_reused: 0,
                second_replayed: 2,
                second_reused_any: false,
                same_report: true,
            },
        },
        ReplayCacheTestCase {
            description: "a truncated cache replays every case instead of failing",
            second_scope: "",
            between_runs: truncate_cache,
            expected_outcome: ReplayCacheOutcome {
                first_reused: 0,
                second_replayed: 2,
                second_reused_any: false,
                same_report: true,
            },
        },
        ReplayCacheTestCase {
            description: "a re-recorded case replays alone",
            second_scope: "",
            between_runs: redate_one_recording,
            expected_outcome: ReplayCacheOutcome {
                first_reused: 0,
                second_replayed: 1,
                second_reused_any: true,
                same_report: true,
            },
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            replay_cache_runs(test_case.second_scope, test_case.between_runs),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}
