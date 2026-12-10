use crate::helpers::run_beside_policy;
use crate::test_types::ExplainTestCase;

#[test]
fn given_a_code_or_known_difference_when_explained_then_it_prints_or_the_command_exits_2() {
    let test_cases = [
        ExplainTestCase {
            description: "a code prints its title, explanation, help and example",
            arguments: &["explain", "SBL0203"],
            policy_file: None,
            input: "",
            expected_exit_code: Some(0),
            expected_stdout_mentions: &[
                "SBL0203 qualify_without_window: QUALIFY needs a window function\n\n",
                "Snowflake error 992",
                "help: move the condition to WHERE or HAVING",
                "example:\n    echo \"SELECT 1 QUALIFY TRUE\" | sqlbabel check\n",
            ],
            expected_stderr_mention: "",
        },
        ExplainTestCase {
            description: "a guard's former name in any case finds its code",
            arguments: &["explain", "e_guard_ast_depth_exceeded"],
            policy_file: None,
            input: "",
            expected_exit_code: Some(0),
            expected_stdout_mentions: &[
                "SBL0105 ast_depth_exceeded (formerly E_GUARD_AST_DEPTH_EXCEEDED): ",
            ],
            expected_stderr_mention: "",
        },
        ExplainTestCase {
            description: "a code's snake_case name finds it",
            arguments: &["explain", "divergence_refused"],
            policy_file: None,
            input: "",
            expected_exit_code: Some(0),
            expected_stdout_mentions: &["SBL0008 divergence_refused: "],
            expected_stderr_mention: "",
        },
        ExplainTestCase {
            description: "a helper macro prints its call, what it computes and its definition",
            arguments: &["explain", "sqlbabel.variant_text_v1"],
            policy_file: None,
            input: "",
            expected_exit_code: Some(0),
            expected_stdout_mentions: &[
                "sqlbabel.variant_text_v1(babel_site, babel_value): helper macro",
                "CREATE OR REPLACE MACRO sqlbabel.json_escaped_v1(",
            ],
            expected_stderr_mention: "",
        },
        ExplainTestCase {
            description: "a DuckDB to BigQuery known difference lists the characters it covers",
            arguments: &["explain", "case_mapping"],
            policy_file: None,
            input: "",
            expected_exit_code: Some(0),
            expected_stdout_mentions: &[
                "case_mapping: Plain LOWER and UPPER map a few rare characters differently\n",
                "Upper case differs for U+00DF, U+0149,",
            ],
            expected_stderr_mention: "",
        },
        ExplainTestCase {
            description: "the DuckDB to BigQuery JSON difference names the four kinds of JSON and its raise",
            arguments: &["explain", "json_syntax_raise"],
            policy_file: None,
            input: "",
            expected_exit_code: Some(0),
            expected_stdout_mentions: &[
                "json_syntax_raise: BigQuery rejects four kinds of JSON DuckDB reads, and misreads escaped surrogates\n",
                "a trailing comma, NaN or Infinity, a number past the double range, and nesting past 500 levels",
                "\nfails with: an error\n",
            ],
            expected_stderr_mention: "",
        },
        ExplainTestCase {
            description: "an unregistered code exits 2 and says so",
            arguments: &["explain", "SBL9999"],
            policy_file: None,
            input: "",
            expected_exit_code: Some(2),
            expected_stdout_mentions: &[],
            expected_stderr_mention: "sqlbabel explain: no diagnostic code, name, former name, known difference or helper macro is `SBL9999`",
        },
        ExplainTestCase {
            description: "a known difference prints its title, what differs, its details and how it fails",
            arguments: &["explain", "hash"],
            policy_file: None,
            input: "",
            expected_exit_code: Some(0),
            expected_stdout_mentions: &[
                "hash: HASH gives a different value in DuckDB\n\nDuckDB computes its own hash",
                "\n\nAnything that uses the hash value itself goes wrong:",
                "\nfine when: Joins, grouping,",
                "\nwrong when: Storing, comparing or sorting by the hash value itself:",
                "\nfails with: a different value\n",
            ],
            expected_stderr_mention: "",
        },
        ExplainTestCase {
            description: "without a sqlbabel.toml, the defaults allow all but four, and mark value differences",
            arguments: &["explain", "--differences"],
            policy_file: None,
            input: "",
            expected_exit_code: Some(0),
            expected_stdout_mentions: &[
                "as the defaults treat them, with no ./sqlbabel.toml:",
                "  json_fidelity             allowed by default  error  JSON",
                "  current_time              allowed by default  value  CURRENT_DATE",
                "  hash                      refused             value  HASH",
                "  declared_offset           allowed by default  value  TIMESTAMP_TZ",
            ],
            expected_stderr_mention: "",
        },
        ExplainTestCase {
            description: "a sqlbabel.toml decides each difference, and project functions need a runtime",
            arguments: &["explain", "--differences"],
            policy_file: Some("sqlbabel.toml"),
            input: "",
            expected_exit_code: Some(0),
            expected_stdout_mentions: &[
                "as the defaults and ./sqlbabel.toml treat them:",
                "  current_time              allowed by sqlbabel.toml  value  CURRENT_DATE",
                "  hash                      refused                   value  HASH",
                "  project_udf               refused                   value  Your Python",
            ],
            expected_stderr_mention: "",
        },
        ExplainTestCase {
            description: "every code lists with its name and title",
            arguments: &["explain", "--codes"],
            policy_file: None,
            input: "",
            expected_exit_code: Some(0),
            expected_stdout_mentions: &[
                "  SBL0001  parse_fidelity ",
                "  SBL0203  qualify_without_window ",
                "`sqlbabel explain <code>` describes one.",
            ],
            expected_stderr_mention: "",
        },
    ];
    for test_case in test_cases {
        let (exit_code, stdout, stderr) = run_beside_policy(
            test_case.arguments,
            (test_case.policy_file, test_case.input),
        );
        let missing: Vec<&str> = test_case
            .expected_stdout_mentions
            .iter()
            .copied()
            .filter(|mention| !stdout.contains(mention))
            .collect();
        assert_eq!(
            (
                exit_code,
                missing,
                stdout.is_empty(),
                stderr.contains(test_case.expected_stderr_mention)
            ),
            (
                test_case.expected_exit_code,
                Vec::<&str>::new(),
                test_case.expected_stdout_mentions.is_empty(),
                true
            ),
            "{}: {stdout}{stderr}",
            test_case.description
        );
    }
}

#[test]
fn given_allowed_known_differences_when_converting_then_verbose_and_json_show_each_use() {
    let test_cases = [
        ExplainTestCase {
            description: "--verbose warns at the use and quotes sqlbabel.toml's reason",
            arguments: &["convert", "--verbose"],
            policy_file: Some("sqlbabel.toml"),
            input: "SELECT '2024-03-10 22:30:00'::TIMESTAMP_NTZ::TIMESTAMP_TZ AS t",
            expected_exit_code: Some(0),
            expected_stdout_mentions: &["SELECT"],
            expected_stderr_mention: "warning: Results that depend on the session time zone need \
                UTC\n --> <stdin>:1:8\n",
        },
        ExplainTestCase {
            description: "the note says the policy file allows it, and why",
            arguments: &["convert", "--verbose"],
            policy_file: Some("sqlbabel.toml"),
            input: "SELECT '2024-03-10 22:30:00'::TIMESTAMP_NTZ::TIMESTAMP_TZ AS t",
            expected_exit_code: Some(0),
            expected_stdout_mentions: &["SELECT"],
            expected_stderr_mention: "= note: allowed by the project's sqlbabel.toml: Converted SQL is proven \
                only in sessions whose time zone is UTC",
        },
        ExplainTestCase {
            description: "without a sqlbabel.toml the note says the default allows it",
            arguments: &["convert", "--verbose"],
            policy_file: None,
            input: "SELECT CURRENT_DATE AS d",
            expected_exit_code: Some(0),
            expected_stdout_mentions: &["SELECT"],
            expected_stderr_mention: "between runs\n  |\n  = note: allowed by default\n",
        },
        ExplainTestCase {
            description: "--json places each use and keeps the old divergences field",
            arguments: &["convert", "--json"],
            policy_file: None,
            input: "SELECT 1 AS n,\n  CURRENT_DATE AS d",
            expected_exit_code: Some(0),
            expected_stdout_mentions: &[
                "\"name\": \"current_time\",",
                "\"name\": \"session_timezone_utc\",",
                "\"fails_with\": \"a different value\",\n      \"allowed_by\": \"default\",\n      \
                 \"reason\": null,\n      \"construct\": \"fn:CURRENT_DATE\",\n      \"line\": 2,\n      \
                 \"column\": 3",
                "\"divergences\": {\n    \"current_time\": [",
            ],
            expected_stderr_mention: "",
        },
    ];
    for test_case in test_cases {
        let (exit_code, stdout, stderr) = run_beside_policy(
            test_case.arguments,
            (test_case.policy_file, test_case.input),
        );
        let missing: Vec<&str> = test_case
            .expected_stdout_mentions
            .iter()
            .copied()
            .filter(|mention| !stdout.contains(mention))
            .collect();
        assert_eq!(
            (
                exit_code,
                missing,
                stderr.contains(test_case.expected_stderr_mention)
            ),
            (test_case.expected_exit_code, Vec::<&str>::new(), true),
            "{}: {stdout}{stderr}",
            test_case.description
        );
    }
}
