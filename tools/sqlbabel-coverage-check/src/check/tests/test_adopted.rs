use crate::check::models::Reason;
use crate::check::tests::helpers::{
    adopt, adopted_as, adopted_line, adopted_outcome, append_receipt, case_line, missing_case_tree,
    orphan_receipt, outcome, receipt_line, rejecting_bare_top, structural, suppress_top, top_form,
    verified_tree,
};
use crate::check::tests::test_types::{AdoptedTestCase, MissingCaseTestCase};

#[test]
fn given_adopted_rows_when_checking_then_each_judges_its_own_refusal_or_the_check_fails() {
    let test_cases = [
        AdoptedTestCase {
            description: "a refusal whose case is gone and no row adopts: an orphan without SQL",
            mutate: orphan_receipt,
            parse: rejecting_bare_top,
            expected_outcome: outcome(&[], &["orphan-1"], &[], &["orphan-1"]),
        },
        AdoptedTestCase {
            description: "the same refusal adopted, which the parser rejects",
            mutate: |root| {
                orphan_receipt(root);
                adopt(root, &[adopted_line("orphan-1", "SELECT TOP")]);
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(&[], &[], &[], &[]),
        },
        AdoptedTestCase {
            description: "the same refusal adopted, which the parser accepts",
            mutate: |root| {
                orphan_receipt(root);
                adopt(root, &[adopted_line("orphan-1", "SELECT TOP")]);
            },
            parse: structural,
            expected_outcome: outcome(&[], &[], &["orphan-1"], &[]),
        },
        AdoptedTestCase {
            description: "a row with no receipt: not a former orphan",
            mutate: |root| adopt(root, &[adopted_line("orphan-1", "SELECT TOP")]),
            parse: rejecting_bare_top,
            expected_outcome: outcome(
                &["adopted orphan-1: no current receipt refused its statement as syntax"],
                &[],
                &[],
                &[],
            ),
        },
        AdoptedTestCase {
            description: "a row whose receipt the engine accepted: not a refusal",
            mutate: |root| {
                append_receipt(
                    root,
                    &receipt_line(&case_line("orphan-1", "", "SELECT TOP", &[]), "accepted"),
                );
                adopt(root, &[adopted_line("orphan-1", "SELECT TOP")]);
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(
                &["adopted orphan-1: no current receipt refused its statement as syntax"],
                &[],
                &["orphan-1"],
                &[],
            ),
        },
        AdoptedTestCase {
            description: "a row whose SQL is not its receipt's statement",
            mutate: |root| {
                orphan_receipt(root);
                adopt(root, &[adopted_line("orphan-1", "SELECT TOP TOP")]);
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(
                &["adopted orphan-1: no current receipt refused its statement as syntax"],
                &[],
                &[],
                &["orphan-1"],
            ),
        },
        AdoptedTestCase {
            description: "the same id adopted twice",
            mutate: |root| {
                orphan_receipt(root);
                let row: String = adopted_line("orphan-1", "SELECT TOP");
                adopt(root, &[row.clone(), row]);
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(&["orphan-1: declared twice"], &[], &[], &[]),
        },
        AdoptedTestCase {
            description: "a row adopting the id of a current case",
            mutate: |root| adopt(root, &[adopted_line("select-from", "SELECT FROM")]),
            parse: structural,
            expected_outcome: outcome(&["select-from: declared twice"], &[], &[], &[]),
        },
        AdoptedTestCase {
            description: "a row citing an obligation",
            mutate: |root| {
                orphan_receipt(root);
                let row: String = adopted_line("orphan-1", "SELECT TOP").replace(
                    "\"obligations\":[]",
                    "\"obligations\":[\"sf.query.select.top.o001\"]",
                );
                adopt(root, &[row]);
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(&["adopted orphan-1: cites an obligation"], &[], &[], &[]),
        },
        AdoptedTestCase {
            description: "a row expecting the statement to parse",
            mutate: |root| {
                orphan_receipt(root);
                let row: String = adopted_line("orphan-1", "SELECT TOP")
                    .replace("\"expect\":\"reject\"", "\"expect\":\"accept\"");
                adopt(root, &[row]);
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(
                &["adopted orphan-1: expects reject, with no stage"],
                &[],
                &[],
                &[],
            ),
        },
        AdoptedTestCase {
            description: "a row with no reason",
            mutate: |root| {
                orphan_receipt(root);
                adopt(root, &[adopted_as(serde_json::json!({"reason": null}))]);
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(
                &[
                    "adopted orphan-1: needs a reason: former_orphan, suppressed_option, not_documented or documented_restriction",
                ],
                &[],
                &[],
                &[],
            ),
        },
        AdoptedTestCase {
            description: "a suppressed option naming an entry limits.toml does not have",
            mutate: |root| {
                orphan_receipt(root);
                suppress_top(root);
                adopt(
                    root,
                    &[adopted_as(serde_json::json!({
                        "reason": "suppressed_option",
                        "suppressed": {"form": "sf.query.select.top", "kind": "alternative", "target": "TOP ALL"},
                    }))],
                );
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(
                &[
                    "adopted orphan-1: suppress entry sf.query.select.top alternative \"TOP ALL\" is not in limits.toml",
                ],
                &[],
                &[],
                &[],
            ),
        },
        AdoptedTestCase {
            description: "a suppressed option naming the entry limits.toml has",
            mutate: |root| {
                orphan_receipt(root);
                suppress_top(root);
                adopt(
                    root,
                    &[adopted_as(serde_json::json!({
                        "reason": "suppressed_option",
                        "suppressed": {"form": "sf.query.select.top", "kind": "alternative", "target": "TOP <n>"},
                    }))],
                );
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(&[], &[], &[], &[]),
        },
        AdoptedTestCase {
            description: "a suppressed option naming no entry",
            mutate: |root| {
                orphan_receipt(root);
                adopt(
                    root,
                    &[adopted_as(
                        serde_json::json!({"reason": "suppressed_option"}),
                    )],
                );
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(
                &[
                    "adopted orphan-1: names a limits.toml suppress entry exactly when its reason is suppressed_option",
                ],
                &[],
                &[],
                &[],
            ),
        },
        AdoptedTestCase {
            description: "an undocumented construct naming a suppress entry",
            mutate: |root| {
                orphan_receipt(root);
                suppress_top(root);
                adopt(
                    root,
                    &[adopted_as(serde_json::json!({
                        "reason": "not_documented",
                        "suppressed": {"form": "sf.query.select.top", "kind": "alternative", "target": "TOP <n>"},
                    }))],
                );
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(
                &[
                    "adopted orphan-1: names a limits.toml suppress entry exactly when its reason is suppressed_option",
                ],
                &[],
                &[],
                &[],
            ),
        },
        AdoptedTestCase {
            description: "a documented restriction naming a catalogued form",
            mutate: |root| {
                orphan_receipt(root);
                adopt(
                    root,
                    &[adopted_as(serde_json::json!({
                        "reason": "documented_restriction",
                        "restriction": {"form": "sf.query.select.top", "citation": "sql-select#top: TOP needs a count"},
                    }))],
                );
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(&[], &[], &[], &[]),
        },
        AdoptedTestCase {
            description: "a documented restriction naming a form the catalogue does not have",
            mutate: |root| {
                orphan_receipt(root);
                adopt(
                    root,
                    &[adopted_as(serde_json::json!({
                        "reason": "documented_restriction",
                        "restriction": {"form": "sf.query.select.limit", "citation": "sql-select#top: TOP needs a count"},
                    }))],
                );
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(
                &["adopted orphan-1: restricted form sf.query.select.limit is not catalogued"],
                &[],
                &[],
                &[],
            ),
        },
        AdoptedTestCase {
            description: "a documented restriction naming no form",
            mutate: |root| {
                orphan_receipt(root);
                adopt(
                    root,
                    &[adopted_as(
                        serde_json::json!({"reason": "documented_restriction"}),
                    )],
                );
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(
                &[
                    "adopted orphan-1: names a restriction exactly when its reason is documented_restriction",
                ],
                &[],
                &[],
                &[],
            ),
        },
        AdoptedTestCase {
            description: "a documented restriction with a blank citation",
            mutate: |root| {
                orphan_receipt(root);
                adopt(
                    root,
                    &[adopted_as(serde_json::json!({
                        "reason": "documented_restriction",
                        "restriction": {"form": "sf.query.select.top", "citation": " "},
                    }))],
                );
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(
                &[
                    "adopted orphan-1: a documented restriction cites the documentation that rules it out",
                ],
                &[],
                &[],
                &[],
            ),
        },
        AdoptedTestCase {
            description: "a documented restriction with no citation",
            mutate: |root| {
                orphan_receipt(root);
                adopt(
                    root,
                    &[adopted_as(serde_json::json!({
                        "reason": "documented_restriction",
                        "restriction": {"form": "sf.query.select.top"},
                    }))],
                );
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(
                &["adopted/query.jsonl:1: missing field `citation` at line 1 column 155"],
                &[],
                &[],
                &[],
            ),
        },
        AdoptedTestCase {
            description: "an undocumented construct naming a restriction",
            mutate: |root| {
                orphan_receipt(root);
                adopt(
                    root,
                    &[adopted_as(serde_json::json!({
                        "reason": "not_documented",
                        "restriction": {"form": "sf.query.select.top", "citation": "sql-select#top"},
                    }))],
                );
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(
                &[
                    "adopted orphan-1: names a restriction exactly when its reason is documented_restriction",
                ],
                &[],
                &[],
                &[],
            ),
        },
        AdoptedTestCase {
            description: "a reason outside the four",
            mutate: |root| {
                orphan_receipt(root);
                adopt(
                    root,
                    &[adopted_as(serde_json::json!({"reason": "new_receipt"}))],
                );
            },
            parse: rejecting_bare_top,
            expected_outcome: outcome(
                &[
                    "adopted/query.jsonl:1: unknown variant `new_receipt`, expected one of \
                   `former_orphan`, `suppressed_option`, `not_documented`, `documented_restriction` at line 1 column 99",
                ],
                &[],
                &[],
                &[],
            ),
        },
    ];
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("tempdir");
        verified_tree(directory.path());
        (test_case.mutate)(directory.path());
        assert_eq!(
            adopted_outcome(directory.path(), test_case.parse),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_adopted_row_with_a_missing_cases_sql_when_checking_then_the_obligation_stays_missing() {
    let test_cases = [
        MissingCaseTestCase {
            description: "no row adopts the obligation's negative neighbour",
            mutate: missing_case_tree,
            expected_reasons: vec![Reason::MissingCase],
            expected_satisfied: 1,
        },
        MissingCaseTestCase {
            description: "a row adopts it: no obligation satisfied and the fingerprint the review binds unchanged",
            mutate: |root| {
                missing_case_tree(root);
                adopt(root, &[adopted_line("orphan-1", "SELECT TOP")]);
            },
            expected_reasons: vec![Reason::MissingCase],
            expected_satisfied: 1,
        },
    ];
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("tempdir");
        verified_tree(directory.path());
        (test_case.mutate)(directory.path());
        assert_eq!(
            top_form(directory.path()),
            (test_case.expected_reasons, test_case.expected_satisfied),
            "{}",
            test_case.description
        );
    }
}
