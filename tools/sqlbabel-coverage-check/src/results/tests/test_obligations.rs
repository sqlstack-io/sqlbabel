use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;

use clap::Parser;

use crate::check::tests::helpers::write;
use crate::cli::_helpers::results_command::results;
use crate::cli::models::{Arguments, Common};
use crate::results::constants::STATEMENTS_FORMAT;
use crate::results::main::diff_results::diff_results;
use crate::results::models::{
    ObligationState, RecordedStatement, ResultState, ResultsBaseline, StatementOutcome,
};
use crate::results::tests::helpers::{
    CITED_IFF, COUNT_IF_CASE, DIVERGED, DIVERGENCE, LINKS, RAISING, UNSIGNED_LINKS, citing,
    convert_refused, convert_refused_signoff, convert_refused_state, copy_folder, count_if_cases,
    declared, declared_signoff, declared_state, effect_citation, iff_obligation, measure_declared,
    measure_declared_citing, measure_linked, measure_listed, measure_no_overload,
    measure_obligations, measure_raising, measure_tolerant, obligation, raising_signoff, reaching,
    statement, stray_count_if, tree,
};
use crate::results::tests::test_types::{
    CitedFormTestCase, ConvertRefusalTestCase, CreditedRejectionTestCase, DeclaredRefusalTestCase,
    ErrorOnlyTypeTestCase, NoOverloadTestCase, ObligationDiffTestCase, ObligationLoadTestCase,
    ObligationStateTestCase, ObligationsCliTestCase, RefusalElsewhereTestCase,
    RefusalObligationTestCase, ResultsArgumentsTestCase, ResultsRootsTestCase, SetupKeyTestCase,
    ShellLinkTestCase, UnreachedCitationTestCase,
};

/// The statement under COUNT_IF's form that matches Snowflake, cited by no obligation.
const MATCHING: &str = "translation/functions/count-if.toml#t009";

#[test]
fn given_malformed_obligations_when_loading_then_each_is_a_load_error() {
    let cited = citing(COUNT_IF_CASE);
    let test_cases = [
        ObligationLoadTestCase {
            description: "a required obligation with no cases and no held reason",
            obligations: obligation(1, "cases = []\nrequired = true"),
            retired: "",
            expected_problem: "needs a non-empty held reason",
        },
        ObligationLoadTestCase {
            description: "a held obligation whose reason is blank",
            obligations: obligation(1, "cases = []\nrequired = true\nheld = \"  \""),
            retired: "",
            expected_problem: "needs a non-empty held reason",
        },
        ObligationLoadTestCase {
            description: "a held obligation that also cites a case",
            obligations: obligation(1, &format!("{cited}\nheld = \"parse gap\"")),
            retired: "",
            expected_problem: "with cases has neither held nor reason",
        },
        ObligationLoadTestCase {
            description: "held on an obligation that is not required",
            obligations: obligation(
                1,
                "cases = []\nrequired = false\nheld = \"x\"\nreason = \"y\"",
            ),
            retired: "",
            expected_problem: "held is for required obligations",
        },
        ObligationLoadTestCase {
            description: "a reason on a required obligation without cases",
            obligations: obligation(1, "cases = []\nrequired = true\nreason = \"x\""),
            retired: "",
            expected_problem: "a required obligation has no reason",
        },
        ObligationLoadTestCase {
            description: "an obligation that is not required, without a reason",
            obligations: obligation(1, "cases = []\nrequired = false"),
            retired: "",
            expected_problem: "needs a non-empty reason",
        },
        ObligationLoadTestCase {
            description: "an obligation that is not required but cites a case",
            obligations: obligation(
                1,
                &format!("cases = [\"cases/{COUNT_IF_CASE}\"]\nrequired = false\nreason = \"x\""),
            ),
            retired: "",
            expected_problem: "cites no cases",
        },
        ObligationLoadTestCase {
            description: "an unknown key",
            obligations: obligation(1, &format!("{cited}\nweight = 2")),
            retired: "",
            expected_problem: "unknown field `weight`",
        },
        ObligationLoadTestCase {
            description: "a form the catalogue does not hold",
            obligations: obligation(1, &cited).replace(
                "form = \"sf.functions.count-if\"",
                "form = \"sf.functions.count-if-not\"",
            ),
            retired: "",
            expected_problem: "not a catalogued form still in its source",
        },
        ObligationLoadTestCase {
            description: "an id declared twice",
            obligations: obligation(1, &cited) + &obligation(1, &cited),
            retired: "",
            expected_problem: "declared twice",
        },
        ObligationLoadTestCase {
            description: "an id that is not the form's",
            obligations: obligation(1, &cited).replace("count-if.t001", "iff.t001"),
            retired: "",
            expected_problem: "the id is not sf.functions.count-if.t<digits>",
        },
        ObligationLoadTestCase {
            description: "a boundary without a subkind",
            obligations: obligation(1, &cited).replace("type_combination", "boundary"),
            retired: "",
            expected_problem: "needs a subkind",
        },
        ObligationLoadTestCase {
            description: "a case whose .. parts leave the cases root, for a valid case file there",
            obligations: obligation(
                1,
                &citing("translation/functions/../../../outside/count-if.toml#t001"),
            ),
            retired: "",
            expected_problem: "whose path has an empty, . or .. part",
        },
        ObligationLoadTestCase {
            description: "a case with an empty part, which an absolute path also leaves",
            obligations: obligation(1, &citing("translation/functions//count-if.toml#t001")),
            retired: "",
            expected_problem: "whose path has an empty, . or .. part",
        },
        ObligationLoadTestCase {
            description: "a case with a . part",
            obligations: obligation(1, &citing("translation/functions/./count-if.toml#t001")),
            retired: "",
            expected_problem: "whose path has an empty, . or .. part",
        },
        ObligationLoadTestCase {
            description: "a case under another family",
            obligations: obligation(
                1,
                "cases = [\"cases/translation/query/x.toml#t001\"]\nrequired = true",
            ),
            retired: "",
            expected_problem: "is not cases/translation/functions/<file>.toml#<id>",
        },
        ObligationLoadTestCase {
            description: "a retired id reused in obligations/",
            obligations: obligation(1, &cited),
            retired: "[[retired]]\nid = \"sf.functions.count-if.t001\"\nform = \"sf.functions.count-if\"\nreason = \"r\"\n",
            expected_problem: "the id is reused in obligations/",
        },
        ObligationLoadTestCase {
            description: "a retired id replaced by an obligation that does not exist",
            obligations: obligation(1, &cited),
            retired: "[[retired]]\nid = \"sf.functions.count-if.t002\"\nform = \"sf.functions.count-if\"\nreason = \"r\"\nreplaced_by = [\"sf.functions.count-if.t404\"]\n",
            expected_problem: "is not a live obligation",
        },
        ObligationLoadTestCase {
            description: "a retired id without a reason",
            obligations: obligation(1, &cited),
            retired: "[[retired]]\nid = \"sf.functions.count-if.t002\"\nform = \"sf.functions.count-if\"\nreason = \" \"\n",
            expected_problem: "needs its form and a reason",
        },
        ObligationLoadTestCase {
            description: "a cited case of another form",
            obligations: obligation(1, &citing("translation/functions/iff.toml#t001")),
            retired: "",
            expected_problem: "a case of sf.functions.iff",
        },
        ObligationLoadTestCase {
            description: "a cited case file that does not exist",
            obligations: obligation(1, &citing("translation/functions/count-if-gone.toml#t001")),
            retired: "",
            expected_problem: "count-if-gone.toml",
        },
        ObligationLoadTestCase {
            description: "a cited case no statement records",
            obligations: obligation(1, &citing("translation/functions/count-if.toml#t404")),
            retired: "",
            expected_problem: "no recorded statement is the case",
        },
    ];
    for test_case in test_cases {
        let problems = measure_obligations(
            vec![statement(
                COUNT_IF_CASE,
                StatementOutcome::Matching,
                &["fn:COUNT_IF"],
            )],
            (&test_case.obligations, test_case.retired),
        )
        .err()
        .unwrap_or_default();
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains(test_case.expected_problem)),
            "{}: {problems:?}",
            test_case.description
        );
    }
}

#[test]
fn given_obligations_when_measuring_then_a_form_matches_only_when_every_required_one_is_met() {
    let met = obligation(1, &citing(COUNT_IF_CASE));
    let test_cases = [
        ObligationStateTestCase {
            description: "the cited case matches only within a declared float tolerance: met, but the form is not exact",
            cited_outcome: StatementOutcome::MatchingWithinUlps,
            other_outcome: StatementOutcome::MatchingWithinUlps,
            obligations: met.clone(),
            expected_form: ResultState::MatchingWithinUlps,
            expected_states: vec![ObligationState::Met],
        },
        ObligationStateTestCase {
            description: "a case within a float tolerance beside an exact one: the form is not exact",
            cited_outcome: StatementOutcome::Matching,
            other_outcome: StatementOutcome::MatchingWithinUlps,
            obligations: met.clone(),
            expected_form: ResultState::MatchingWithinUlps,
            expected_states: vec![ObligationState::Met],
        },
        ObligationStateTestCase {
            description: "the cited case matches",
            cited_outcome: StatementOutcome::Matching,
            other_outcome: StatementOutcome::Matching,
            obligations: met.clone(),
            expected_form: ResultState::Matching,
            expected_states: vec![ObligationState::Met],
        },
        ObligationStateTestCase {
            description: "a type combination whose cited case diverged as declared: an uncited matching case of its form never meets it",
            cited_outcome: StatementOutcome::DeclaredDivergence,
            other_outcome: StatementOutcome::Matching,
            obligations: met.clone(),
            expected_form: ResultState::Refused,
            expected_states: vec![ObligationState::Unmet],
        },
        ObligationStateTestCase {
            description: "the cited case only has its shape recorded, beside a matching statement",
            cited_outcome: StatementOutcome::ShapeOnly,
            other_outcome: StatementOutcome::Matching,
            obligations: met.clone(),
            expected_form: ResultState::UnmetObligations,
            expected_states: vec![ObligationState::Unmet],
        },
        ObligationStateTestCase {
            description: "the cited case has no Snowflake result",
            cited_outcome: StatementOutcome::UnrecordedTranslates,
            other_outcome: StatementOutcome::Matching,
            obligations: met.clone(),
            expected_form: ResultState::Refused,
            expected_states: vec![ObligationState::Unmet],
        },
        ObligationStateTestCase {
            description: "every obligation is met, but a case no obligation cites has no Snowflake result",
            cited_outcome: StatementOutcome::UnrecordedRefused,
            other_outcome: StatementOutcome::Matching,
            obligations: obligation(1, &citing(MATCHING)),
            expected_form: ResultState::Refused,
            expected_states: vec![ObligationState::Met],
        },
        ObligationStateTestCase {
            description: "one of two cited cases only has its shape recorded",
            cited_outcome: StatementOutcome::ShapeOnly,
            other_outcome: StatementOutcome::Matching,
            obligations: obligation(
                1,
                &format!(
                    "cases = [\"cases/{MATCHING}\", \"cases/{COUNT_IF_CASE}\"]\nrequired = true"
                ),
            ),
            expected_form: ResultState::UnmetObligations,
            expected_states: vec![ObligationState::Unmet],
        },
        ObligationStateTestCase {
            description: "no obligation declared: matching rows alone do not match the form",
            cited_outcome: StatementOutcome::Matching,
            other_outcome: StatementOutcome::Matching,
            obligations: String::new(),
            expected_form: ResultState::NoObligations,
            expected_states: vec![],
        },
        ObligationStateTestCase {
            description: "only an unmeasured obligation: no required one, so the form cannot match",
            cited_outcome: StatementOutcome::Matching,
            other_outcome: StatementOutcome::Matching,
            obligations: obligation(
                3,
                "cases = []\nrequired = false\nreason = \"row order unspecified\"",
            ),
            expected_form: ResultState::NoObligations,
            expected_states: vec![ObligationState::Unmeasured],
        },
        ObligationStateTestCase {
            description: "a held obligation is never met, though every statement matches",
            cited_outcome: StatementOutcome::Matching,
            other_outcome: StatementOutcome::Matching,
            obligations: met.clone()
                + &obligation(2, "cases = []\nrequired = true\nheld = \"waits on #118\""),
            expected_form: ResultState::UnmetObligations,
            expected_states: vec![ObligationState::Met, ObligationState::Held],
        },
        ObligationStateTestCase {
            description: "an unmeasured obligation is never met and does not block the form",
            cited_outcome: StatementOutcome::Matching,
            other_outcome: StatementOutcome::Matching,
            obligations: met
                + &obligation(
                    3,
                    "cases = []\nrequired = false\nreason = \"row order unspecified\"",
                ),
            expected_form: ResultState::Matching,
            expected_states: vec![ObligationState::Met, ObligationState::Unmeasured],
        },
    ];
    for test_case in test_cases {
        let report = measure_obligations(
            vec![
                statement(MATCHING, test_case.other_outcome, &["fn:COUNT_IF"]),
                statement(COUNT_IF_CASE, test_case.cited_outcome, &["fn:COUNT_IF"]),
            ],
            (&test_case.obligations, ""),
        )
        .expect("measures");
        let form = report
            .form_results
            .iter()
            .find(|form| form.id == "sf.functions.count-if")
            .expect("form");
        let states: Vec<ObligationState> = report.obligation_states.values().copied().collect();
        assert_eq!(
            (form.state, states, report.obligations.met),
            (
                test_case.expected_form,
                test_case.expected_states.clone(),
                test_case
                    .expected_states
                    .iter()
                    .filter(|state| **state == ObligationState::Met)
                    .count()
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_case_matching_within_ulps_charged_elsewhere_when_measuring_obligations_then_it_counts_neither_for_nor_against()
 {
    let test_cases = [
        ObligationStateTestCase {
            description: "the only cited case matches within ULPs charged to IFF: the obligation stays unmet",
            cited_outcome: StatementOutcome::MatchingWithinUlps,
            other_outcome: StatementOutcome::Matching,
            obligations: obligation(1, &citing(COUNT_IF_CASE)),
            expected_form: ResultState::UnmetObligations,
            expected_states: vec![ObligationState::Unmet],
        },
        ObligationStateTestCase {
            description: "an exactly matching cited case meets it",
            cited_outcome: StatementOutcome::Matching,
            other_outcome: StatementOutcome::Matching,
            obligations: obligation(1, &citing(COUNT_IF_CASE)),
            expected_form: ResultState::Matching,
            expected_states: vec![ObligationState::Met],
        },
        ObligationStateTestCase {
            description: "cited beside an exactly matching case: that case alone meets it",
            cited_outcome: StatementOutcome::MatchingWithinUlps,
            other_outcome: StatementOutcome::Matching,
            obligations: obligation(
                1,
                &format!(
                    "cases = [\"cases/{COUNT_IF_CASE}\", \"cases/{MATCHING}\"]\nrequired = true"
                ),
            ),
            expected_form: ResultState::Matching,
            expected_states: vec![ObligationState::Met],
        },
        ObligationStateTestCase {
            description: "cited beside a differing case: that case alone fails it",
            cited_outcome: StatementOutcome::MatchingWithinUlps,
            other_outcome: StatementOutcome::Differs,
            obligations: obligation(
                1,
                &format!(
                    "cases = [\"cases/{COUNT_IF_CASE}\", \"cases/{MATCHING}\"]\nrequired = true"
                ),
            ),
            expected_form: ResultState::Differs,
            expected_states: vec![ObligationState::Unmet],
        },
    ];
    for test_case in test_cases {
        let report = measure_tolerant(
            vec![
                statement(MATCHING, test_case.other_outcome, &["fn:COUNT_IF"]),
                statement(
                    COUNT_IF_CASE,
                    test_case.cited_outcome,
                    &["fn:IFF", "fn:COUNT_IF"],
                ),
            ],
            (LINKS, &test_case.obligations, ""),
            &["fn:IFF"],
        )
        .expect("measures");
        let form = report
            .form_results
            .iter()
            .find(|form| form.id == "sf.functions.count-if")
            .expect("form");
        let states: Vec<ObligationState> = report.obligation_states.values().copied().collect();
        assert_eq!(
            (form.state, states),
            (test_case.expected_form, test_case.expected_states.clone()),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_grammar_form_no_key_tells_apart_when_measuring_then_only_its_listed_obligations_cases_link_it()
 {
    let test_cases = [
        CitedFormTestCase {
            description: "listed, and its one obligation cites a matching case",
            cited: CITED_IFF,
            obligations: iff_obligation(1, "t001"),
            outcomes: [StatementOutcome::Matching, StatementOutcome::Matching],
            refused: &[],
            expected_state: Some(ResultState::Matching),
            expected_problem: "",
        },
        CitedFormTestCase {
            description: "not listed: its cited case reaches nothing of the form, which fails",
            cited: "",
            obligations: iff_obligation(1, "t001"),
            outcomes: [StatementOutcome::Matching, StatementOutcome::Matching],
            refused: &[],
            expected_state: None,
            expected_problem: "no statement of the case reaches its obligation's form",
        },
        CitedFormTestCase {
            description: "listed, but one of two obligations cites a case recorded only in shape: partly covered stays unmatched",
            cited: CITED_IFF,
            obligations: iff_obligation(1, "t001") + &iff_obligation(2, "t002"),
            outcomes: [StatementOutcome::Matching, StatementOutcome::ShapeOnly],
            refused: &[],
            expected_state: Some(ResultState::UnmetObligations),
            expected_problem: "",
        },
        CitedFormTestCase {
            description: "listed, and its cited case is refused",
            cited: CITED_IFF,
            obligations: iff_obligation(1, "t001"),
            outcomes: [StatementOutcome::Refused, StatementOutcome::Matching],
            refused: &[],
            expected_state: Some(ResultState::Refused),
            expected_problem: "",
        },
        CitedFormTestCase {
            description: "listed, but its cited case is refused for another form's construct: the refusal does not link it",
            cited: CITED_IFF,
            obligations: iff_obligation(1, "t001"),
            outcomes: [StatementOutcome::Refused, StatementOutcome::Matching],
            refused: &["fn:COUNT_IF"],
            expected_state: Some(ResultState::Unmeasured),
            expected_problem: "",
        },
        CitedFormTestCase {
            description: "a differing case of its own file that no obligation cites does not link it",
            cited: CITED_IFF,
            obligations: iff_obligation(1, "t001"),
            outcomes: [StatementOutcome::Matching, StatementOutcome::Differs],
            refused: &[],
            expected_state: Some(ResultState::Matching),
            expected_problem: "",
        },
        CitedFormTestCase {
            description: "listed, but its cited case never holds the group's shared key: unreached",
            cited: "[[cited_forms]]\nforms = [\"sf.functions.iff\"]\nreason = \"r\"\nconstructs = [\"node:case\"]\n",
            obligations: iff_obligation(1, "t001"),
            outcomes: [StatementOutcome::Matching, StatementOutcome::Matching],
            refused: &[],
            expected_state: None,
            expected_problem: "no statement of the case reaches its obligation's form",
        },
        CitedFormTestCase {
            description: "listed with an empty list of shared keys",
            cited: "[[cited_forms]]\nforms = [\"sf.functions.iff\"]\nreason = \"r\"\nconstructs = []\n",
            obligations: iff_obligation(1, "t001"),
            outcomes: [StatementOutcome::Matching, StatementOutcome::Matching],
            refused: &[],
            expected_state: None,
            expected_problem: "cited_forms sf.functions.iff: needs constructs",
        },
        CitedFormTestCase {
            description: "listed without the constructs field",
            cited: "[[cited_forms]]\nforms = [\"sf.functions.iff\"]\nreason = \"r\"\n",
            obligations: iff_obligation(1, "t001"),
            outcomes: [StatementOutcome::Matching, StatementOutcome::Matching],
            refused: &[],
            expected_state: None,
            expected_problem: "missing field `constructs`",
        },
        CitedFormTestCase {
            description: "listed with no required obligation citing a case",
            cited: CITED_IFF,
            obligations: String::new(),
            outcomes: [StatementOutcome::Matching, StatementOutcome::Matching],
            refused: &[],
            expected_state: None,
            expected_problem: "cited_forms: sf.functions.iff has no required obligation citing a case",
        },
        CitedFormTestCase {
            description: "listed and also linked by a construct key",
            cited: "[[cited_forms]]\nforms = [\"sf.query.select\"]\nreason = \"r\"\nconstructs = [\"node:column\"]\n",
            obligations: iff_obligation(1, "t001"),
            outcomes: [StatementOutcome::Matching, StatementOutcome::Matching],
            refused: &[],
            expected_state: None,
            expected_problem: "cited_forms: sf.query.select also links by construct",
        },
    ];
    for test_case in test_cases {
        let [first, second] = test_case.outcomes;
        let constructs: Vec<&str> = [&["node:column"], test_case.refused].concat();
        let mut refused = statement("translation/functions/iff.toml#t001", first, &constructs);
        refused.refused = test_case
            .refused
            .iter()
            .map(|key| (*key).to_owned())
            .collect();
        let measured = measure_linked(
            vec![
                refused,
                statement(
                    "translation/functions/iff.toml#t002",
                    second,
                    &["node:column"],
                ),
            ],
            &format!("{LINKS}{}", test_case.cited),
            (&test_case.obligations, ""),
        );
        let state = measured.as_ref().ok().map(|report| {
            report
                .form_results
                .iter()
                .find(|form| form.id == "sf.functions.iff")
                .expect("form")
                .state
        });
        let problems = measured.err().unwrap_or_default().join("; ");
        assert_eq!(
            state, test_case.expected_state,
            "{}: {problems}",
            test_case.description
        );
        assert!(
            problems.contains(test_case.expected_problem),
            "{}: {problems}",
            test_case.description
        );
    }
}

#[test]
fn given_obligations_when_running_the_results_command_then_the_json_reports_each_bucket() {
    let test_cases = [
        ObligationsCliTestCase {
            description: "a held and an unmeasured obligation land in their own buckets",
            obligations: Some(
                obligation(1, &citing(COUNT_IF_CASE))
                    + &obligation(2, "cases = []\nrequired = true\nheld = \"parse gap\"")
                    + &obligation(3, "cases = []\nrequired = false\nreason = \"unspecified\""),
            ),
            unsigned: UNSIGNED_LINKS,
            expected_exit: ExitCode::SUCCESS,
            expected_buckets: Some((1, 1, 1, 3)),
        },
        ObligationsCliTestCase {
            description: "no obligations directory fails the command, not zero obligations",
            obligations: None,
            unsigned: UNSIGNED_LINKS,
            expected_exit: ExitCode::FAILURE,
            expected_buckets: None,
        },
        ObligationsCliTestCase {
            description: "a required obligation without cases or held fails the command",
            obligations: Some(obligation(1, "cases = []\nrequired = true")),
            unsigned: UNSIGNED_LINKS,
            expected_exit: ExitCode::FAILURE,
            expected_buckets: None,
        },
        ObligationsCliTestCase {
            description: "an unsigned link subject the list leaves out fails the measure",
            obligations: Some(obligation(1, &citing(COUNT_IF_CASE))),
            unsigned: "",
            expected_exit: ExitCode::FAILURE,
            expected_buckets: Some((1, 0, 0, 1)),
        },
    ];
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("directory");
        let root = tree(&directory.path().join("coverage"));
        let translation = directory.path().join("coverage/translation");
        write(&translation, "form-links.toml", LINKS);
        write(&translation, "unsigned-signoffs.toml", test_case.unsigned);
        test_case
            .obligations
            .iter()
            .for_each(|obligations| write(&translation, "obligations/functions.toml", obligations));
        count_if_cases(directory.path());
        let statements = serde_json::json!({
            "format": STATEMENTS_FORMAT,
            "statements": [
                statement(MATCHING, StatementOutcome::Matching, &["fn:COUNT_IF"]),
                statement(COUNT_IF_CASE, StatementOutcome::Matching, &["fn:COUNT_IF"]),
            ],
        });
        write(directory.path(), "statements.json", &statements.to_string());
        write(directory.path(), "policy.toml", "");
        let report_path = directory.path().join("report.json");
        let exit = results(
            (
                Some(&directory.path().join("statements.json")),
                Some(&directory.path().join("policy.toml")),
                &directory.path().join("cases"),
            ),
            ((true, false), Some(&report_path), None),
            &Common {
                root,
                evidence: None,
                json: true,
            },
        )
        .unwrap_or_else(|exit| exit);
        let buckets = std::fs::read_to_string(&report_path).ok().map(|text| {
            let report: serde_json::Value = serde_json::from_str(&text).expect("report JSON");
            let baseline: ResultsBaseline = serde_json::from_str(
                &std::fs::read_to_string(translation.join("results-baseline.json"))
                    .expect("baseline"),
            )
            .expect("baseline JSON");
            let count = |key: &str| report["obligations"][key].as_u64().unwrap_or(u64::MAX);
            (
                count("met"),
                count("held"),
                count("unmeasured"),
                u64::try_from(baseline.obligations.len()).unwrap_or(u64::MAX),
            )
        });
        assert_eq!(
            (exit, buckets),
            (test_case.expected_exit, test_case.expected_buckets),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_met_obligation_when_it_stops_being_met_then_the_diff_regresses() {
    let id = "sf.functions.count-if.t001";
    let baseline = |state: Option<ObligationState>, retired: bool| ResultsBaseline {
        obligations: state
            .map(|state| (id.to_owned(), state))
            .into_iter()
            .collect(),
        retired: retired.then(|| id.to_owned()).into_iter().collect(),
        ..ResultsBaseline::default()
    };
    let test_cases = [
        ObligationDiffTestCase {
            description: "met to unmet regresses",
            before: ObligationState::Met,
            after: Some(ObligationState::Unmet),
            retired: false,
            expected_regressions: 1,
        },
        ObligationDiffTestCase {
            description: "met to held regresses",
            before: ObligationState::Met,
            after: Some(ObligationState::Held),
            retired: false,
            expected_regressions: 1,
        },
        ObligationDiffTestCase {
            description: "unmet to met is an improvement",
            before: ObligationState::Unmet,
            after: Some(ObligationState::Met),
            retired: false,
            expected_regressions: 0,
        },
        ObligationDiffTestCase {
            description: "held to unmet is a change, not a regression",
            before: ObligationState::Held,
            after: Some(ObligationState::Unmet),
            retired: false,
            expected_regressions: 0,
        },
        ObligationDiffTestCase {
            description: "an unmet obligation deleted without a tombstone regresses",
            before: ObligationState::Unmet,
            after: None,
            retired: false,
            expected_regressions: 1,
        },
        ObligationDiffTestCase {
            description: "a met obligation retired in retired-obligations.toml is a change",
            before: ObligationState::Met,
            after: None,
            retired: true,
            expected_regressions: 0,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            diff_results(
                &baseline(Some(test_case.before), false),
                &baseline(test_case.after, test_case.retired),
                &BTreeMap::new(),
            )
            .regressions
            .len(),
            test_case.expected_regressions,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_stale_local_cases_when_the_named_roots_lack_them_then_the_results_command_fails() {
    let test_cases = [
        ResultsRootsTestCase {
            description: "the named roots hold every case, so the files check out",
            evidence: "pinned/syntax",
            cases: "pinned/convert/cases",
            unsigned: UNSIGNED_LINKS,
            expected_exit: ExitCode::SUCCESS,
        },
        ResultsRootsTestCase {
            description: "a missing translation cases root fails, though cases/ holds a copy",
            evidence: "pinned/syntax",
            cases: "pinned/convert/missing",
            unsigned: UNSIGNED_LINKS,
            expected_exit: ExitCode::FAILURE,
        },
        ResultsRootsTestCase {
            description: "a translation cases root without the cited case fails, though cases/ has it",
            evidence: "pinned/syntax",
            cases: "pinned/convert/empty",
            unsigned: UNSIGNED_LINKS,
            expected_exit: ExitCode::FAILURE,
        },
        ResultsRootsTestCase {
            description: "an evidence root without the syntax cases fails, though coverage/syntax/cases has them",
            evidence: "pinned/empty",
            cases: "pinned/convert/cases",
            unsigned: UNSIGNED_LINKS,
            expected_exit: ExitCode::FAILURE,
        },
        ResultsRootsTestCase {
            description: "an unsigned link subject the list leaves out fails the files check",
            evidence: "pinned/syntax",
            cases: "pinned/convert/cases",
            unsigned: "",
            expected_exit: ExitCode::FAILURE,
        },
    ];
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("directory");
        let pinned = directory.path().join("pinned");
        // The stale local copies: coverage/syntax/{cases,receipts} and cases/translation.
        let root = tree(&directory.path().join("coverage"));
        count_if_cases(directory.path());
        let translation = directory.path().join("coverage/translation");
        write(&translation, "form-links.toml", LINKS);
        write(&translation, "unsigned-signoffs.toml", test_case.unsigned);
        write(
            &translation,
            "obligations/functions.toml",
            &obligation(1, &citing(COUNT_IF_CASE)),
        );
        copy_folder("cases", &root, &pinned.join("syntax"));
        copy_folder("receipts", &root, &pinned.join("syntax"));
        count_if_cases(&pinned.join("convert"));
        std::fs::create_dir_all(pinned.join("empty")).expect("empty root");
        std::fs::create_dir_all(pinned.join("convert/empty")).expect("empty root");
        let exit = results(
            (None, None, &directory.path().join(test_case.cases)),
            ((false, false), None, None),
            &Common {
                root,
                evidence: Some(directory.path().join(test_case.evidence)),
                json: true,
            },
        )
        .unwrap_or_else(|exit| exit);
        assert_eq!(exit, test_case.expected_exit, "{}", test_case.description);
    }
}

#[test]
fn given_results_arguments_when_parsing_then_both_case_roots_and_the_policy_are_required() {
    let test_cases = [
        ResultsArgumentsTestCase {
            description: "statements with both roots parse",
            arguments: &["s.json", "--policy", "p", "--evidence", "e", "--cases", "c"],
            expected_parses: true,
        },
        ResultsArgumentsTestCase {
            description: "--files-only with both roots parses",
            arguments: &["--files-only", "--evidence", "e", "--cases", "c"],
            expected_parses: true,
        },
        ResultsArgumentsTestCase {
            description: "no --cases is refused, not read from the working directory",
            arguments: &["s.json", "--policy", "p", "--evidence", "e"],
            expected_parses: false,
        },
        ResultsArgumentsTestCase {
            description: "no --evidence is refused, not read from the coverage root",
            arguments: &["s.json", "--policy", "p", "--cases", "c"],
            expected_parses: false,
        },
        ResultsArgumentsTestCase {
            description: "no statements without --files-only is refused",
            arguments: &["--evidence", "e", "--cases", "c"],
            expected_parses: false,
        },
        ResultsArgumentsTestCase {
            description: "statements with --files-only is refused",
            arguments: &["s.json", "--files-only", "--evidence", "e", "--cases", "c"],
            expected_parses: false,
        },
        ResultsArgumentsTestCase {
            description: "statements without --policy are refused",
            arguments: &["s.json", "--evidence", "e", "--cases", "c"],
            expected_parses: false,
        },
        ResultsArgumentsTestCase {
            description: "--policy with --files-only is refused",
            arguments: &[
                "--files-only",
                "--policy",
                "p",
                "--evidence",
                "e",
                "--cases",
                "c",
            ],
            expected_parses: false,
        },
    ];
    for test_case in test_cases {
        let arguments = ["syntax-coverage", "results"]
            .iter()
            .chain(test_case.arguments);
        assert_eq!(
            Arguments::try_parse_from(arguments).is_ok(),
            test_case.expected_parses,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_declared_refusals_when_measuring_then_only_signed_raises_of_the_named_divergence_are_set_aside()
 {
    let code = || vec![format!("divergence:{DIVERGENCE}")];
    let diverged = || vec![(DIVERGED, StatementOutcome::DeclaredDivergence, code())];
    let other = "translation/functions/count-if.toml#t070";
    let test_cases = [
        DeclaredRefusalTestCase {
            description: "a signed group listing the raise: matching with declared refusals",
            statements: diverged(),
            declared: declared(DIVERGENCE, &[DIVERGED]),
            review: declared_signoff(DIVERGENCE, &[DIVERGED]),
            expected_state: Some((ResultState::MatchingWithDeclaredRefusals, 0, 1)),
            expected_problem: "",
        },
        DeclaredRefusalTestCase {
            description: "no declared refusals at all: the raise refuses the form, as before",
            statements: diverged(),
            declared: String::new(),
            review: String::new(),
            expected_state: Some((ResultState::Refused, 0, 0)),
            expected_problem: "",
        },
        DeclaredRefusalTestCase {
            description: "a group no reviewer signed: the form stays refused",
            statements: diverged(),
            declared: declared(DIVERGENCE, &[DIVERGED]),
            review: String::new(),
            expected_state: Some((ResultState::Refused, 0, 0)),
            expected_problem: "",
        },
        DeclaredRefusalTestCase {
            description: "a sign-off of another statement list: stale, so the form stays refused",
            statements: diverged(),
            declared: declared(DIVERGENCE, &[DIVERGED]),
            review: declared_signoff(DIVERGENCE, &[DIVERGED, other]),
            expected_state: Some((ResultState::Refused, 0, 0)),
            expected_problem: "",
        },
        DeclaredRefusalTestCase {
            description: "a second raise the group does not list: the form stays refused",
            statements: vec![
                (DIVERGED, StatementOutcome::DeclaredDivergence, code()),
                (other, StatementOutcome::DeclaredDivergence, code()),
            ],
            declared: declared(DIVERGENCE, &[DIVERGED]),
            review: declared_signoff(DIVERGENCE, &[DIVERGED]),
            expected_state: Some((ResultState::Refused, 0, 0)),
            expected_problem: "",
        },
        DeclaredRefusalTestCase {
            description: "a listed statement beside one that differs: the form differs",
            statements: vec![
                (DIVERGED, StatementOutcome::DeclaredDivergence, code()),
                (other, StatementOutcome::Differs, Vec::new()),
            ],
            declared: declared(DIVERGENCE, &[DIVERGED]),
            review: declared_signoff(DIVERGENCE, &[DIVERGED]),
            expected_state: Some((ResultState::Differs, 0, 0)),
            expected_problem: "",
        },
        DeclaredRefusalTestCase {
            description: "a listed statement beside one matching within ULPs: within ULPs, never exact",
            statements: vec![
                (DIVERGED, StatementOutcome::DeclaredDivergence, code()),
                (other, StatementOutcome::MatchingWithinUlps, Vec::new()),
            ],
            declared: declared(DIVERGENCE, &[DIVERGED]),
            review: declared_signoff(DIVERGENCE, &[DIVERGED]),
            expected_state: Some((ResultState::MatchingWithinUlps, 0, 0)),
            expected_problem: "",
        },
        DeclaredRefusalTestCase {
            description: "the listed statement raised another divergence",
            statements: vec![(
                DIVERGED,
                StatementOutcome::DeclaredDivergence,
                vec!["divergence:other".to_owned()],
            )],
            declared: declared(DIVERGENCE, &[DIVERGED]),
            review: declared_signoff(DIVERGENCE, &[DIVERGED]),
            expected_state: None,
            expected_problem: "guard alone raised",
        },
        DeclaredRefusalTestCase {
            description: "the listed statement was refused at convert time, not raised on DuckDB",
            statements: vec![(DIVERGED, StatementOutcome::Refused, code())],
            declared: declared(DIVERGENCE, &[DIVERGED]),
            review: declared_signoff(DIVERGENCE, &[DIVERGED]),
            expected_state: None,
            expected_problem: "guard alone raised",
        },
        DeclaredRefusalTestCase {
            description: "the listed statement is not recorded",
            statements: Vec::new(),
            declared: declared(DIVERGENCE, &[DIVERGED]),
            review: declared_signoff(DIVERGENCE, &[DIVERGED]),
            expected_state: None,
            expected_problem: "guard alone raised",
        },
        DeclaredRefusalTestCase {
            description: "a statement listed twice",
            statements: diverged(),
            declared: declared(DIVERGENCE, &[DIVERGED, DIVERGED]),
            review: String::new(),
            expected_state: None,
            expected_problem: "is also in overflow",
        },
    ];
    for test_case in test_cases {
        let measured = declared_state(
            &test_case.statements,
            (&test_case.declared, &test_case.review),
        );

        assert_eq!(
            measured.as_ref().ok().copied(),
            test_case.expected_state,
            "{}: {measured:?}",
            test_case.description
        );
        assert!(
            measured
                .err()
                .unwrap_or_default()
                .contains(test_case.expected_problem),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_declared_convert_refusals_when_measuring_then_only_signed_exact_refusals_with_recorded_receipts_are_set_aside()
 {
    use StatementOutcome::{DeclaredDivergence, Matching, Refused, UnrecordedRefused};
    const CODE: &str = "SBL0003";
    const KEY: &str = "fn:COUNT_IF";
    const RECEIPT: &str = "translation/functions/count-if.toml#t070";
    let group = |statements: &[&str], receipts: &[&str]| {
        (
            convert_refused((CODE, KEY), receipts, statements),
            convert_refused_signoff((CODE, KEY), receipts, statements),
        )
    };
    let (declared, review) = group(&[DIVERGED], &[RECEIPT]);
    let with_receipt = |outcome, code, construct| {
        vec![
            (DIVERGED, outcome, code, construct),
            (RECEIPT, Matching, "", ""),
        ]
    };
    let test_cases = [
        ConvertRefusalTestCase {
            description: "a signed group listing the exact refusal: matching with declared refusals, counted apart and never as matching",
            statements: with_receipt(Refused, CODE, KEY),
            declared: declared.clone(),
            review: review.clone(),
            expected: Some((ResultState::MatchingWithDeclaredRefusals, 0, 1, 0, 1)),
            expected_problem: "",
        },
        ConvertRefusalTestCase {
            description: "a group no reviewer signed sets nothing aside",
            statements: with_receipt(Refused, CODE, KEY),
            declared: declared.clone(),
            review: String::new(),
            expected: Some((ResultState::Refused, 0, 0, 0, 0)),
            expected_problem: "",
        },
        ConvertRefusalTestCase {
            description: "a sign-off of other receipts is stale and sets nothing aside",
            statements: with_receipt(Refused, CODE, KEY),
            declared: declared.clone(),
            review: group(&[DIVERGED], &[COUNT_IF_CASE]).1,
            expected: Some((ResultState::Refused, 0, 0, 0, 0)),
            expected_problem: "",
        },
        ConvertRefusalTestCase {
            description: "the listed statement was refused with another code",
            statements: with_receipt(Refused, "SBL0002", KEY),
            declared: declared.clone(),
            review: review.clone(),
            expected: None,
            expected_problem: "convert refused with SBL0003 on fn:COUNT_IF alone",
        },
        ConvertRefusalTestCase {
            description: "the listed statement was refused on another construct",
            statements: with_receipt(Refused, CODE, "fn:IFF"),
            declared: declared.clone(),
            review: review.clone(),
            expected: None,
            expected_problem: "convert refused with SBL0003 on fn:COUNT_IF alone",
        },
        ConvertRefusalTestCase {
            description: "the listed statement is not refused: it converts and matches",
            statements: with_receipt(Matching, CODE, KEY),
            declared: declared.clone(),
            review: review.clone(),
            expected: None,
            expected_problem: "convert refused with",
        },
        ConvertRefusalTestCase {
            description: "the listed statement raised a divergence in DuckDB rather than being refused",
            statements: with_receipt(DeclaredDivergence, CODE, KEY),
            declared: declared.clone(),
            review: review.clone(),
            expected: None,
            expected_problem: "convert refused with",
        },
        ConvertRefusalTestCase {
            description: "the listed statement has no recorded source result",
            statements: with_receipt(UnrecordedRefused, CODE, KEY),
            declared: declared.clone(),
            review: review.clone(),
            expected: None,
            expected_problem: "convert refused with",
        },
        ConvertRefusalTestCase {
            description: "the counterexample receipt is not recorded",
            statements: vec![(DIVERGED, Refused, CODE, KEY)],
            declared: declared.clone(),
            review: review.clone(),
            expected: None,
            expected_problem: "receipt translation/functions/count-if.toml#t070 is no statement with a recorded source result",
        },
        ConvertRefusalTestCase {
            description: "the counterexample receipt has no recorded source result",
            statements: vec![
                (DIVERGED, Refused, CODE, KEY),
                (RECEIPT, UnrecordedRefused, CODE, KEY),
            ],
            declared: declared.clone(),
            review: review.clone(),
            expected: None,
            expected_problem: "is no statement with a recorded source result",
        },
        ConvertRefusalTestCase {
            description: "a group with no receipts",
            statements: with_receipt(Refused, CODE, KEY),
            declared: group(&[DIVERGED], &[]).0,
            review: group(&[DIVERGED], &[]).1,
            expected: None,
            expected_problem: "needs a refusal code, a construct, a reason, receipts and statements",
        },
        ConvertRefusalTestCase {
            description: "a statement in a divergence group too",
            statements: with_receipt(Refused, CODE, KEY),
            declared: format!(
                "{}{declared}",
                crate::results::tests::helpers::declared(DIVERGENCE, &[DIVERGED])
            ),
            review: review.clone(),
            expected: None,
            expected_problem: "is also in overflow",
        },
    ];
    for test_case in test_cases {
        let measured = convert_refused_state(
            &test_case.statements,
            (&test_case.declared, &test_case.review),
        );

        assert_eq!(
            measured.as_ref().ok().copied(),
            test_case.expected,
            "{}: {measured:?}",
            test_case.description
        );
        assert!(
            measured
                .err()
                .unwrap_or_default()
                .contains(test_case.expected_problem),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_rejection_kept_refused_by_valid_siblings_when_measuring_then_only_a_signed_group_of_every_sibling_credits_it()
 {
    use StatementOutcome::{MatchingRejection, Refused};
    const KEY: &str = "fn:COUNT_IF";
    const OTHER_KEY: &str = "fn:IFF";
    const FIRST: &str = "translation/functions/count-if.toml#t068";
    const SECOND: &str = "translation/functions/count-if.toml#t069";
    const OTHER: &str = "translation/functions/count-if.toml#t071";
    const ELSEWHERE: &str = "translation/functions/iff.toml#t001";
    const RECEIPT: &str = "translation/functions/count-if.toml#t070";
    const REJECTION: &str = "translation/functions/count-if.toml#t080";
    let group = |construct: &str, statements: &[&str]| {
        (
            convert_refused(("SBL0002", construct), &[RECEIPT], statements),
            convert_refused_signoff(("SBL0002", construct), &[RECEIPT], statements),
        )
    };
    let (both, both_review) = group(KEY, &[FIRST, SECOND]);
    let test_cases = [
        CreditedRejectionTestCase {
            description: "a signed group listing every sibling credits the rejection: matching with declared refusals",
            siblings: &[FIRST, SECOND],
            declared: both.clone(),
            review: both_review.clone(),
            expected_outcome: MatchingRejection,
            expected_state: ResultState::MatchingWithDeclaredRefusals,
        },
        CreditedRejectionTestCase {
            description: "an unsigned group credits nothing",
            siblings: &[FIRST, SECOND],
            declared: both.clone(),
            review: String::new(),
            expected_outcome: Refused,
            expected_state: ResultState::Refused,
        },
        CreditedRejectionTestCase {
            description: "a signed group covering only some siblings leaves the rejection refused",
            siblings: &[FIRST, SECOND],
            declared: group(KEY, &[FIRST]).0,
            review: group(KEY, &[FIRST]).1,
            expected_outcome: Refused,
            expected_state: ResultState::Refused,
        },
        CreditedRejectionTestCase {
            description: "a sibling of the same file refused on another key does not count, though its group is signed",
            siblings: &[OTHER],
            declared: group(OTHER_KEY, &[OTHER]).0,
            review: group(OTHER_KEY, &[OTHER]).1,
            expected_outcome: Refused,
            expected_state: ResultState::Refused,
        },
        CreditedRejectionTestCase {
            description: "a sibling of another file does not count, though it is refused on the key and signed",
            siblings: &[ELSEWHERE],
            declared: group(KEY, &[ELSEWHERE]).0,
            review: group(KEY, &[ELSEWHERE]).1,
            expected_outcome: Refused,
            expected_state: ResultState::Refused,
        },
        CreditedRejectionTestCase {
            description: "a rejection verify names no siblings for, as one refused under SBL0002, is never credited",
            siblings: &[],
            declared: both.clone(),
            review: both_review.clone(),
            expected_outcome: Refused,
            expected_state: ResultState::Refused,
        },
    ];
    for test_case in test_cases {
        let refused = |reference: &str, code: &str, construct: &str| RecordedStatement {
            codes: vec![code.to_owned()],
            refused: vec![construct.to_owned()],
            ..statement(reference, Refused, &[KEY])
        };
        let statements = vec![
            statement(COUNT_IF_CASE, StatementOutcome::Matching, &[KEY]),
            statement(RECEIPT, StatementOutcome::Matching, &[KEY]),
            refused(FIRST, "SBL0002", KEY),
            refused(SECOND, "SBL0002", KEY),
            RecordedStatement {
                rejection_siblings: test_case
                    .siblings
                    .iter()
                    .map(|sibling| (*sibling).to_owned())
                    .collect(),
                ..refused(REJECTION, "SBL0003", KEY)
            },
            RecordedStatement {
                constructs: vec![OTHER_KEY.to_owned()],
                ..refused(OTHER, "SBL0002", OTHER_KEY)
            },
            RecordedStatement {
                constructs: vec![OTHER_KEY.to_owned()],
                ..refused(ELSEWHERE, "SBL0002", KEY)
            },
        ];

        let report = measure_declared(statements, (&test_case.declared, &test_case.review))
            .unwrap_or_else(|problems| panic!("{}: {problems:?}", test_case.description));

        let state = report
            .form_results
            .iter()
            .find(|form| form.id == "sf.functions.count-if")
            .map(|form| form.state);
        assert_eq!(
            (report.statement_outcomes.get(REJECTION).copied(), state),
            (
                Some(test_case.expected_outcome),
                Some(test_case.expected_state)
            ),
            "{}",
            test_case.description
        );
        assert_eq!(
            report.credited_rejections.contains(REJECTION),
            test_case.expected_outcome == MatchingRejection,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_shell_link_when_measuring_then_only_its_cited_cases_credit_it_and_no_refusal_lands_on_no_form()
 {
    use StatementOutcome::{Differs, Matching, Refused, UnrecordedRefused};
    const IDENTIFIER: &[&str] = &["spelling:identifier"];
    const WITH_SELECT: &[&str] = &["spelling:identifier", "node:select"];
    const WITH_COLUMN: &[&str] = &["spelling:identifier", "node:column"];
    const COUNT_IF_EFFECT: &str = "[[obligation]]\nid = \"sf.functions.count-if.t001\"\n\
        form = \"sf.functions.count-if\"\nkind = \"effect\"\ntarget = \"no input\"\nnote = \"n\"\n\
        catches = \"c\"\nreading = \"r\"\ncases = []\nrequired = false\nreason = \"r\"\n";
    let cited = iff_obligation(1, "t001");
    let test_cases = [
        ShellLinkTestCase {
            description: "its cited case matches, and a refusal naming another form's construct leaves it matching",
            links: "",
            obligations: cited.clone(),
            cited: (Matching, &[]),
            other: (Refused, WITH_SELECT, &["node:select"]),
            expected_state: Some(ResultState::Matching),
            expected_problem: "",
        },
        ShellLinkTestCase {
            description: "a pending case refused for another form's construct still counts against it, as it keys it",
            links: "",
            obligations: cited.clone(),
            cited: (Matching, &[]),
            other: (UnrecordedRefused, WITH_SELECT, &["node:select"]),
            expected_state: Some(ResultState::Refused),
            expected_problem: "",
        },
        ShellLinkTestCase {
            description: "a match of another form's case does not credit it, so a cited case refused for another form leaves it unmeasured",
            links: "",
            obligations: cited.clone(),
            cited: (Refused, &["node:select"]),
            other: (Matching, WITH_SELECT, &[]),
            expected_state: Some(ResultState::Unmeasured),
            expected_problem: "",
        },
        ShellLinkTestCase {
            description: "a refusal of its own construct refuses it",
            links: "",
            obligations: cited.clone(),
            cited: (Matching, &[]),
            other: (Refused, WITH_SELECT, &["spelling:identifier"]),
            expected_state: Some(ResultState::Refused),
            expected_problem: "",
        },
        ShellLinkTestCase {
            description: "a refusal of the whole statement refuses it",
            links: "",
            obligations: cited.clone(),
            cited: (Matching, &[]),
            other: (Refused, WITH_SELECT, &["statement"]),
            expected_state: Some(ResultState::Refused),
            expected_problem: "",
        },
        ShellLinkTestCase {
            description: "a refusal naming no form, of a statement linking no other form, refuses it",
            links: "",
            obligations: cited.clone(),
            cited: (Matching, &[]),
            other: (Refused, WITH_COLUMN, &["node:column"]),
            expected_state: Some(ResultState::Refused),
            expected_problem: "",
        },
        ShellLinkTestCase {
            description: "a refusal naming no form, of a statement linking another form, refuses that form instead",
            links: "",
            obligations: cited.clone(),
            cited: (Matching, &[]),
            other: (
                Refused,
                &["spelling:identifier", "node:column", "node:select"],
                &["node:column"],
            ),
            expected_state: Some(ResultState::Matching),
            expected_problem: "",
        },
        ShellLinkTestCase {
            description: "a statement that differs and links no other form counts against it",
            links: "",
            obligations: cited.clone(),
            cited: (Matching, &[]),
            other: (Differs, IDENTIFIER, &[]),
            expected_state: Some(ResultState::Differs),
            expected_problem: "",
        },
        ShellLinkTestCase {
            description: "a statement that differs and links another form counts against that form",
            links: "",
            obligations: cited.clone(),
            cited: (Matching, &[]),
            other: (Differs, WITH_SELECT, &[]),
            expected_state: Some(ResultState::Matching),
            expected_problem: "",
        },
        ShellLinkTestCase {
            description: "a refusal naming a form the statement does not use, of a statement linking no other form, refuses it too",
            links: "",
            obligations: cited.clone(),
            cited: (Matching, &[]),
            other: (Refused, IDENTIFIER, &["node:select"]),
            expected_state: Some(ResultState::Refused),
            expected_problem: "",
        },
        ShellLinkTestCase {
            description: "a query statement that differs, whose only other form takes only effect statements, counts against it",
            links: "",
            obligations: cited.clone() + COUNT_IF_EFFECT,
            cited: (Matching, &[]),
            other: (Differs, &["spelling:identifier", "fn:COUNT_IF"], &[]),
            expected_state: Some(ResultState::Differs),
            expected_problem: "",
        },
        ShellLinkTestCase {
            description: "its only cited case refused whole: it does not match",
            links: "",
            obligations: cited.clone(),
            cited: (Refused, &[]),
            other: (Matching, WITH_SELECT, &[]),
            expected_state: Some(ResultState::Refused),
            expected_problem: "",
        },
        ShellLinkTestCase {
            description: "its only cited case differs: it does not match",
            links: "",
            obligations: cited.clone(),
            cited: (Differs, &[]),
            other: (Matching, WITH_SELECT, &[]),
            expected_state: Some(ResultState::Differs),
            expected_problem: "",
        },
        ShellLinkTestCase {
            description: "a shell form with no required obligation citing a case is a load error",
            links: "",
            obligations: String::new(),
            cited: (Matching, &[]),
            other: (Matching, WITH_SELECT, &[]),
            expected_state: None,
            expected_problem: "shell link: sf.functions.iff has no required obligation citing a case",
        },
        ShellLinkTestCase {
            description: "a form linked both as a shell and not is a load error",
            links: "[[link]]\nconstructs = [\"node:window_function\"]\nforms = [\"sf.functions.iff\"]\n",
            obligations: cited.clone(),
            cited: (Matching, &[]),
            other: (Matching, WITH_SELECT, &[]),
            expected_state: None,
            expected_problem: "sf.functions.iff is a shell form in another link",
        },
    ];
    for test_case in test_cases {
        let (cited_outcome, cited_refused) = test_case.cited;
        let mut cited = statement(
            "translation/functions/iff.toml#t001",
            cited_outcome,
            WITH_SELECT,
        );
        cited.refused = cited_refused.iter().map(|key| (*key).to_owned()).collect();
        let (other_outcome, other_constructs, other_refused) = test_case.other;
        let mut other = statement(
            "translation/functions/count-if.toml#t009",
            other_outcome,
            other_constructs,
        );
        other.refused = other_refused.iter().map(|key| (*key).to_owned()).collect();
        let links = format!(
            "{LINKS}[[link]]\nconstructs = [\"spelling:identifier\"]\nforms = [\"sf.functions.iff\"]\nshell = true\n{}",
            test_case.links
        );
        let measured = measure_linked(vec![cited, other], &links, (&test_case.obligations, ""));
        let state = measured.as_ref().ok().map(|report| {
            report
                .form_results
                .iter()
                .find(|form| form.id == "sf.functions.iff")
                .expect("form")
                .state
        });
        let problems = measured.err().unwrap_or_default().join("; ");
        assert_eq!(
            state, test_case.expected_state,
            "{}: {problems}",
            test_case.description
        );
        assert!(
            problems.contains(test_case.expected_problem),
            "{}: {problems}",
            test_case.description
        );
    }
}

#[test]
fn given_an_obligation_citing_a_refused_case_when_measuring_then_only_a_signed_group_makes_it_a_declared_refusal_never_matching()
 {
    use StatementOutcome::{Matching, Refused};
    const CODE: &str = "SBL0003";
    const KEY: &str = "fn:COUNT_IF";
    const RECEIPT: &str = "translation/functions/count-if.toml#t070";
    let declared = convert_refused((CODE, KEY), &[RECEIPT], &[DIVERGED]);
    let review = convert_refused_signoff((CODE, KEY), &[RECEIPT], &[DIVERGED]);
    let statements = |extra: Option<(&'static str, StatementOutcome)>| {
        let mut statements = vec![
            (COUNT_IF_CASE, Matching, "", ""),
            (DIVERGED, Refused, CODE, KEY),
            (RECEIPT, Matching, "", ""),
        ];
        statements.extend(extra.map(|(reference, outcome)| (reference, outcome, "", "")));
        statements
    };
    let test_cases = [
        RefusalObligationTestCase {
            description: "citing only the signed group's statement: a declared refusal, the form matching apart from it",
            statements: statements(None),
            cited: vec![DIVERGED],
            review: review.clone(),
            expected_states: (
                ObligationState::DeclaredRefusal,
                ResultState::MatchingWithDeclaredRefusals,
            ),
        },
        RefusalObligationTestCase {
            description: "the same group unsigned leaves the obligation unmet",
            statements: statements(None),
            cited: vec![DIVERGED],
            review: String::new(),
            expected_states: (ObligationState::Unmet, ResultState::Refused),
        },
        RefusalObligationTestCase {
            description: "a matching case beside the signed refusal is mixed: the obligation stays unmet and the form never matches",
            statements: statements(None),
            cited: vec![COUNT_IF_CASE, DIVERGED],
            review: review.clone(),
            expected_states: (ObligationState::Unmet, ResultState::UnmetObligations),
        },
        RefusalObligationTestCase {
            description: "a refused case outside the group beside the signed refusal leaves the obligation unmet",
            statements: statements(Some((MATCHING, Refused))),
            cited: vec![DIVERGED, MATCHING],
            review: review.clone(),
            expected_states: (ObligationState::Unmet, ResultState::Refused),
        },
        RefusalObligationTestCase {
            description: "an obligation citing only matching cases stays met while the signed group sets its own statement aside",
            statements: statements(None),
            cited: vec![COUNT_IF_CASE],
            review: review.clone(),
            expected_states: (
                ObligationState::Met,
                ResultState::MatchingWithDeclaredRefusals,
            ),
        },
    ];
    for test_case in test_cases {
        let statements: Vec<RecordedStatement> = test_case
            .statements
            .iter()
            .map(|(reference, outcome, code, construct)| RecordedStatement {
                codes: vec![(*code).to_owned()],
                refused: vec![(*construct).to_owned()],
                ..statement(reference, *outcome, &["fn:COUNT_IF"])
            })
            .collect();
        let report =
            measure_declared_citing(statements, (&declared, &test_case.review), &test_case.cited)
                .unwrap_or_else(|problems| panic!("{}: {problems:?}", test_case.description));

        let form = report
            .form_results
            .iter()
            .find(|form| form.id == "sf.functions.count-if")
            .expect("COUNT_IF's form is measured");
        assert_eq!(
            (
                report.obligation_states["sf.functions.count-if.t001"],
                form.state
            ),
            test_case.expected_states,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_obligation_citing_a_signed_refusal_charged_to_another_form_when_measuring_then_its_form_matches_only_with_declared_refusals()
 {
    use StatementOutcome::{Matching, Refused};
    const CODE: &str = "SBL0003";
    const RECEIPT: &str = "translation/functions/count-if.toml#t070";
    let test_cases = [
        RefusalElsewhereTestCase {
            description: "the refused statement is charged to SUM, so COUNT_IF's one linked statement matches, yet its obligation is a declared refusal",
            key: "fn:SUM",
            expected_states: (
                ObligationState::DeclaredRefusal,
                Some((ResultState::MatchingWithDeclaredRefusals, 1)),
            ),
        },
        RefusalElsewhereTestCase {
            description: "the refused statement is charged to COUNT_IF itself and set aside there, beside its receipt",
            key: "fn:COUNT_IF",
            expected_states: (
                ObligationState::DeclaredRefusal,
                Some((ResultState::MatchingWithDeclaredRefusals, 3)),
            ),
        },
    ];
    for test_case in test_cases {
        let declared = convert_refused((CODE, test_case.key), &[RECEIPT], &[DIVERGED]);
        let review = convert_refused_signoff((CODE, test_case.key), &[RECEIPT], &[DIVERGED]);
        let statements = vec![
            statement(COUNT_IF_CASE, Matching, &["fn:COUNT_IF"]),
            RecordedStatement {
                codes: vec![CODE.to_owned()],
                refused: vec![test_case.key.to_owned()],
                ..statement(
                    DIVERGED,
                    Refused,
                    &BTreeSet::from([test_case.key, "fn:COUNT_IF"])
                        .into_iter()
                        .collect::<Vec<&str>>(),
                )
            },
            statement(RECEIPT, Matching, &[test_case.key]),
        ];

        let report = measure_declared_citing(statements, (&declared, &review), &[DIVERGED])
            .unwrap_or_else(|problems| panic!("{}: {problems:?}", test_case.description));

        let form = report
            .form_results
            .iter()
            .find(|form| form.id == "sf.functions.count-if")
            .map(|form| (form.state, form.statements));
        assert_eq!(
            (report.obligation_states["sf.functions.count-if.t001"], form),
            test_case.expected_states,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_cited_case_when_measuring_then_only_its_own_statement_setup_or_referenced_column_types_reach_the_form()
 {
    let listed = "[[citation]]\nobligation = \"sf.functions.count-if.t001\"\n\
        case = \"cases/translation/functions/count-if.toml#t001\"\n";
    let typed_links = format!(
        "{LINKS}[[link]]\nconstructs = [\"cast:BOOLEAN\"]\nforms = [\"sf.functions.count-if\"]\n"
    );
    let test_cases = [
        UnreachedCitationTestCase {
            description: "the case calls the cited function",
            statement: reaching(&["node:select", "fn:COUNT_IF"], &[], &[]),
            links: LINKS,
            listed: "",
            expected_state: Ok(Some(ObligationState::Met)),
        },
        UnreachedCitationTestCase {
            description: "the case's setup calls the cited function",
            statement: reaching(&["node:select"], &["fn:COUNT_IF", "call:COUNT_IF"], &[]),
            links: LINKS,
            listed: "",
            expected_state: Ok(Some(ObligationState::Met)),
        },
        UnreachedCitationTestCase {
            description: "the case reads a column and uses no construct of the form",
            statement: reaching(&["node:select", "node:column"], &[], &[]),
            links: LINKS,
            listed: "",
            expected_state: Err("no statement of the case reaches"),
        },
        UnreachedCitationTestCase {
            description: "a referenced column's type never reaches a function form, even through a link of its type key",
            statement: reaching(&["node:select", "node:column"], &[], &["cast:BOOLEAN"]),
            links: &typed_links,
            listed: "",
            expected_state: Err("no statement of the case reaches"),
        },
        UnreachedCitationTestCase {
            description: "the case calls another function form",
            statement: reaching(&["node:select", "fn:IFF"], &[], &[]),
            links: LINKS,
            listed: "",
            expected_state: Err("no statement of the case reaches"),
        },
        UnreachedCitationTestCase {
            description: "a listed unreached citation counts unmet though the case matches",
            statement: reaching(&["node:select", "node:column"], &[], &[]),
            links: LINKS,
            listed,
            expected_state: Ok(Some(ObligationState::Unmet)),
        },
        UnreachedCitationTestCase {
            description: "a listed citation that now reaches its form is stale",
            statement: reaching(&["node:select", "fn:COUNT_IF"], &[], &[]),
            links: LINKS,
            listed,
            expected_state: Err("now reaches its obligation's form"),
        },
        UnreachedCitationTestCase {
            description: "a listed entry no obligation cites",
            statement: reaching(&["node:select", "fn:COUNT_IF"], &[], &[]),
            links: LINKS,
            listed: "[[citation]]\nobligation = \"sf.functions.count-if.t001\"\ncase = \"cases/translation/functions/count-if.toml#t404\"\n",
            expected_state: Err("is no citation an obligation makes"),
        },
    ];
    for test_case in test_cases {
        let result = measure_listed(
            vec![test_case.statement],
            (
                test_case.links,
                &obligation(1, &citing(COUNT_IF_CASE)),
                test_case.listed,
            ),
        );
        let shown = format!("{result:?}");
        let observed = result
            .map(|report| {
                report
                    .obligation_states
                    .get("sf.functions.count-if.t001")
                    .copied()
            })
            .map_err(|problems| {
                test_case
                    .expected_state
                    .err()
                    .filter(|text| problems.iter().any(|problem| problem.contains(text)))
                    .unwrap_or("a problem the case does not name")
            });
        assert_eq!(
            observed, test_case.expected_state,
            "{}: {shown}",
            test_case.description
        );
    }
}

#[test]
fn given_cited_forms_keys_when_measuring_then_keys_every_effect_setup_holds_are_counted_apart() {
    let other = "translation/functions/count-if.toml#t009";
    let test_cases = [
        SetupKeyTestCase {
            description: "the group's key is in every effect case's setup: it tells the form apart from none",
            key: "node:create_table",
            expected_counts: (0, 1),
        },
        SetupKeyTestCase {
            description: "the group's key is in only the cited case's setup",
            key: "node:alter_table",
            expected_counts: (1, 0),
        },
    ];
    for test_case in test_cases {
        let effect = |reference: &str, setup: &[&str]| RecordedStatement {
            effect: Some(effect_citation()),
            setup_constructs: setup.iter().map(|key| (*key).to_owned()).collect(),
            fixture_constructs: Vec::new(),
            ..statement(reference, StatementOutcome::Matching, &["node:select"])
        };
        let links = format!(
            "{LINKS}[[cited_forms]]\nforms = [\"sf.functions.count-if\"]\nreason = \"r\"\n\
             constructs = [\"{}\"]\n",
            test_case.key
        );
        let report = measure_listed(
            vec![
                effect(COUNT_IF_CASE, &["node:create_table", "node:alter_table"]),
                effect(other, &["node:create_table"]),
            ],
            (&links, &obligation(1, &citing(COUNT_IF_CASE)), ""),
        )
        .unwrap_or_else(|problems| panic!("{}: {problems:?}", test_case.description));
        assert_eq!(
            (
                report.cited_form_citations.len(),
                report.setup_key_citations.len()
            ),
            test_case.expected_counts,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_no_overload_groups_when_measuring_then_only_a_recorded_42883_meets_error_parity_of_every_form_of_the_name()
 {
    const GROUP: &str = "[[no_overload]]\nfunction = \"COUNT_IF\"\nforms = [\"sf.functions.count-if\"]\n\
        sqlstate = \"42883\"\nreason = \"r\"\n";
    let other = "translation/functions/iff.toml#t001";
    let error = StatementOutcome::MatchingError;
    let test_cases = [
        NoOverloadTestCase {
            description: "the cited case recorded 42883 for a call no overload fits",
            statements: vec![stray_count_if(COUNT_IF_CASE, error, Some("42883"))],
            groups: GROUP,
            kind: "error_parity",
            expected_result: Ok((ObligationState::Met, 1)),
        },
        NoOverloadTestCase {
            description: "a type-combination obligation is not met by a call no overload fits",
            statements: vec![stray_count_if(COUNT_IF_CASE, error, Some("42883"))],
            groups: GROUP,
            kind: "type_combination",
            expected_result: Err("no statement of the case reaches"),
        },
        NoOverloadTestCase {
            description: "without a group, the same case reaches no form",
            statements: vec![stray_count_if(COUNT_IF_CASE, error, Some("42883"))],
            groups: "",
            kind: "error_parity",
            expected_result: Err("no statement of the case reaches"),
        },
        NoOverloadTestCase {
            description: "a case recording another error, 42804, reaches nothing through the group",
            statements: vec![
                stray_count_if(COUNT_IF_CASE, error, Some("42804")),
                stray_count_if(other, error, Some("42883")),
            ],
            groups: GROUP,
            kind: "error_parity",
            expected_result: Err("no statement of the case reaches"),
        },
        NoOverloadTestCase {
            description: "a case matching by rows records no SQLSTATE and reaches nothing through the group",
            statements: vec![
                stray_count_if(COUNT_IF_CASE, StatementOutcome::Matching, None),
                stray_count_if(other, error, Some("42883")),
            ],
            groups: GROUP,
            kind: "error_parity",
            expected_result: Err("no statement of the case reaches"),
        },
        NoOverloadTestCase {
            description: "a group naming an SQLSTATE other than 42883",
            statements: vec![stray_count_if(COUNT_IF_CASE, error, Some("42804"))],
            groups: "[[no_overload]]\nfunction = \"COUNT_IF\"\nforms = [\"sf.functions.count-if\"]\n\
                sqlstate = \"42804\"\nreason = \"r\"\n",
            kind: "error_parity",
            expected_result: Err("is not the no-matching-function error 42883"),
        },
        NoOverloadTestCase {
            description: "a group leaving out a form of the function name",
            statements: vec![stray_count_if(COUNT_IF_CASE, error, Some("42883"))],
            groups: "[[no_overload]]\nfunction = \"COUNT_IF\"\nforms = []\nsqlstate = \"42883\"\n\
                reason = \"r\"\n",
            kind: "error_parity",
            expected_result: Err("must list every form of the function name once"),
        },
        NoOverloadTestCase {
            description: "a group listing a form of another function",
            statements: vec![stray_count_if(COUNT_IF_CASE, error, Some("42883"))],
            groups: "[[no_overload]]\nfunction = \"COUNT_IF\"\n\
                forms = [\"sf.functions.count-if\", \"sf.functions.iff\"]\nsqlstate = \"42883\"\nreason = \"r\"\n",
            kind: "error_parity",
            expected_result: Err("must list every form of the function name once"),
        },
        NoOverloadTestCase {
            description: "a group whose function no recorded statement calls with 42883",
            statements: vec![stray_count_if(
                COUNT_IF_CASE,
                StatementOutcome::Matching,
                None,
            )],
            groups: GROUP,
            kind: "error_parity",
            expected_result: Err("no recorded statement calls it and records 42883"),
        },
    ];
    for test_case in test_cases {
        let result = measure_no_overload(test_case.statements, (test_case.groups, test_case.kind));
        let shown = format!("{result:?}");
        let observed = result
            .map(|report| {
                (
                    report.obligation_states["sf.functions.count-if.t001"],
                    report.no_overload_citations.values().map(Vec::len).sum(),
                )
            })
            .map_err(|problems| {
                test_case
                    .expected_result
                    .err()
                    .filter(|text| problems.iter().any(|problem| problem.contains(text)))
                    .unwrap_or("a problem the case does not name")
            });
        assert_eq!(
            observed, test_case.expected_result,
            "{}: {shown}",
            test_case.description
        );
    }
}

#[test]
fn given_a_type_obligation_whose_cases_only_raise_on_values_when_measuring_then_only_returned_rows_or_a_raising_form_meet_it()
 {
    use StatementOutcome::{Matching, MatchingError, MatchingRejection, MatchingWithinUlps};
    let test_cases = [
        ErrorOnlyTypeTestCase {
            description: "both cases raise on their values: no result type is observed",
            kind: "type_combination",
            outcomes: [MatchingError, MatchingError],
            raising: "",
            signed: false,
            charged_elsewhere: false,
            expected: Ok(ObligationState::Unmet),
        },
        ErrorOnlyTypeTestCase {
            description: "one case raises on its values and one returns rows",
            kind: "type_combination",
            outcomes: [MatchingError, Matching],
            raising: "",
            signed: false,
            charged_elsewhere: false,
            expected: Ok(ObligationState::Met),
        },
        ErrorOnlyTypeTestCase {
            description: "the source refused to compile both: the types themselves are rejected",
            kind: "type_combination",
            outcomes: [MatchingRejection, MatchingRejection],
            raising: "",
            signed: false,
            charged_elsewhere: false,
            expected: Ok(ObligationState::Met),
        },
        ErrorOnlyTypeTestCase {
            description: "a compile refusal does not excuse a case raising on its values",
            kind: "type_combination",
            outcomes: [MatchingRejection, MatchingError],
            raising: "",
            signed: false,
            charged_elsewhere: false,
            expected: Ok(ObligationState::Unmet),
        },
        ErrorOnlyTypeTestCase {
            description: "a form documented to raise: its matching errors meet it",
            kind: "type_combination",
            outcomes: [MatchingError, MatchingError],
            raising: RAISING,
            signed: true,
            charged_elsewhere: false,
            expected: Ok(ObligationState::Met),
        },
        ErrorOnlyTypeTestCase {
            description: "an error parity obligation is met by matching errors",
            kind: "error_parity",
            outcomes: [MatchingError, MatchingError],
            raising: "",
            signed: false,
            charged_elsewhere: false,
            expected: Ok(ObligationState::Met),
        },
        ErrorOnlyTypeTestCase {
            description: "a raising form citing another page than its catalogue source",
            kind: "type_combination",
            outcomes: [MatchingError, MatchingError],
            raising: "[[form]]\nid = \"sf.functions.count-if\"\nsource = \"doc.other\"\nquote = \"It raises.\"\n",
            signed: false,
            charged_elsewhere: false,
            expected: Err("not its catalogue source"),
        },
        ErrorOnlyTypeTestCase {
            description: "a raising form without the sentence saying it raises",
            kind: "type_combination",
            outcomes: [MatchingError, MatchingError],
            raising: "[[form]]\nid = \"sf.functions.count-if\"\nsource = \"doc.select\"\nquote = \"\"\n",
            signed: false,
            charged_elsewhere: false,
            expected: Err("needs its source and the sentence"),
        },
        ErrorOnlyTypeTestCase {
            description: "a raising form no reviewer signed off exempts nothing",
            kind: "type_combination",
            outcomes: [MatchingError, MatchingError],
            raising: RAISING,
            signed: false,
            charged_elsewhere: false,
            expected: Ok(ObligationState::Unmet),
        },
        ErrorOnlyTypeTestCase {
            description: "rows matching within ULPs charged to another form do not count for it",
            kind: "type_combination",
            outcomes: [MatchingError, MatchingWithinUlps],
            raising: "",
            signed: false,
            charged_elsewhere: true,
            expected: Ok(ObligationState::Unmet),
        },
    ];
    for test_case in test_cases {
        let obligations = obligation(
            1,
            &format!("cases = [\"cases/{MATCHING}\", \"cases/{COUNT_IF_CASE}\"]\nrequired = true"),
        )
        .replace("type_combination", test_case.kind);
        let (constructs, tolerance): (&[&str], &[&str]) = match test_case.charged_elsewhere {
            true => (&["fn:IFF", "fn:COUNT_IF"], &["fn:IFF"]),
            false => (&["fn:COUNT_IF"], &[]),
        };
        let review = match test_case.signed {
            true => raising_signoff(),
            false => String::new(),
        };
        let measured = measure_raising(
            vec![
                statement(MATCHING, test_case.outcomes[0], &["fn:COUNT_IF"]),
                statement(COUNT_IF_CASE, test_case.outcomes[1], constructs),
            ],
            (&obligations, test_case.raising, &review),
            tolerance,
        );
        match (measured, test_case.expected) {
            (Ok(report), Ok(state)) => assert_eq!(
                report.obligation_states["sf.functions.count-if.t001"], state,
                "{}",
                test_case.description
            ),
            (Err(problems), Err(fragment)) => assert!(
                problems.iter().any(|problem| problem.contains(fragment)),
                "{}: {problems:?}",
                test_case.description
            ),
            (measured, _) => panic!(
                "{}: {:?}",
                test_case.description,
                measured.map(|report| report.obligation_states)
            ),
        }
    }
}
