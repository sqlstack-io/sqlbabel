use std::collections::BTreeMap;

use crate::check::tests::helpers::{sha256, write};
use crate::results::main::load_tolerance::load_tolerance;
use crate::results::main::results_baseline::results_baseline;
use crate::results::models::{RefusedStatement, ResultState, StatementOutcome};
use crate::results::tests::helpers::receipt_problems;
use crate::results::tests::helpers::{
    BY_NAME, COUNT_IF_CASE, LINKS, SHAPE_FORMS, SPELLED, WITHIN_LINKS, absent_list,
    absent_list_signoff, arity_credits, citing, corrected, corrected_signoff, form_state, list,
    list_signoff, measure, measure_estimated, measure_tolerant, measure_with, nothing, obligation,
    retired, retired_signoff, statement, strings, typed_credits, unfitted_problems,
};
use crate::results::tests::test_types::MicrosecondReceiptTestCase;
use crate::results::tests::test_types::{
    AbsentFunctionTestCase, ArityTestCase, CallShapeTestCase, CorrectedFormBaselineTestCase,
    EnvironmentFaultTestCase, EstimateFormTestCase, FixtureRefusalTestCase, FormStateTestCase,
    LinkTestCase, ListedMatchTestCase, NotTranslatableBaselineTestCase, PendingRefusalTestCase,
    PolicyToleranceTestCase, RefusalTestCase, RefusedConstructTestCase, RefusedStatementTestCase,
    RetiredStatementBaselineTestCase, SignedFunctionTestCase, ToleranceProblemTestCase,
    ToleranceTestCase, TypedCallTestCase, UnfittedCaseTestCase,
};

/// Text calls go to `sf.functions.length`, geometry ones to `sf.functions.length-geometry`.
const LENGTH_TYPES: &str = "[[form]]\nid = \"sf.functions.length\"\nfirst = [\"TEXT\", \"VARCHAR\"]\n\n\
                            [[form]]\nid = \"sf.functions.length-geometry\"\nfirst = [\"LSEG\"]\n";

/// SQLite's aggregate MIN takes one argument and its scalar MIN two or more.
const MIN_FORMS: &[(&str, &str)] = &[
    ("sf.functions.min-aggregate", "MIN ( <x> )"),
    ("sf.functions.min-scalar", "MIN ( <x> , <y> [ , ... ] )"),
];
/// SQLite's DATETIME, with any modifiers, and its modifiers page, whose grammar writes one.
const DATETIME_FORMS: &[(&str, &str)] = &[
    (
        "sf.functions.datetime",
        "DATETIME ( [ <time-value> [ , <modifier> ... ] ] )",
    ),
    (
        "sf.functions.datetime-modifiers",
        "DATETIME ( <time-value> , { 'NNN days' | 'start of month' | 'utc' } )",
    ),
];
/// Databricks' DATE_ADD of days, and of a unit.
const DATE_ADD_FORMS: &[(&str, &str)] = &[
    (
        "sf.functions.date-add",
        "DATE_ADD ( <start_date> , <num_days> )",
    ),
    (
        "sf.functions.date-add3",
        "DATE_ADD ( <unit> , <value> , <expr> )",
    ),
];
/// Databricks' HASH, whose `, ...` repeats its one argument.
const HASH_FORMS: &[(&str, &str)] = &[("sf.functions.hash", "HASH ( <expr1> , ... )")];
/// Snowflake's DATEADD, whose rule's shape leaves out the date part.
const DATEADD_FORMS: &[(&str, &str)] = &[(
    "sf.functions.dateadd",
    "DATEADD( <date_or_time_part>, <value>, <date_or_time_expr> )",
)];

const COUNT_IF: &str = "sf.functions.count-if";
const IFF: &str = "sf.functions.iff";
const SELECT: &str = "sf.query.select";
const COUNT_IF_CONSTRUCTS: &[&str] = &["fn:COUNT_IF", "node:column", "node:select"];
/// A COUNT_IF case matching only within ULPs.
const WITHIN_ULPS: &str = "translation/functions/count-if.toml#t002";

#[test]
fn given_linked_statements_when_measuring_then_the_form_takes_the_weakest_state() {
    let test_cases = [
        FormStateTestCase {
            description: "rows and a matching error both match, but no obligation is declared",
            outcomes: &[StatementOutcome::Matching, StatementOutcome::MatchingError],
            list: nothing,
            review: nothing,
            expected_state: ResultState::NoObligations,
            expected_translatable: 19,
        },
        FormStateTestCase {
            description: "refused for one recorded type: not matching",
            outcomes: &[
                StatementOutcome::Matching,
                StatementOutcome::Matching,
                StatementOutcome::Refused,
            ],
            list: nothing,
            review: nothing,
            expected_state: ResultState::Refused,
            expected_translatable: 19,
        },
        FormStateTestCase {
            description: "a guard raised where Snowflake returned rows",
            outcomes: &[
                StatementOutcome::Matching,
                StatementOutcome::DeclaredDivergence,
            ],
            list: nothing,
            review: nothing,
            expected_state: ResultState::Refused,
            expected_translatable: 19,
        },
        FormStateTestCase {
            description: "types only beside a match: the match decides, then the obligations",
            outcomes: &[StatementOutcome::Matching, StatementOutcome::ShapeOnly],
            list: nothing,
            review: nothing,
            expected_state: ResultState::NoObligations,
            expected_translatable: 19,
        },
        FormStateTestCase {
            description: "only a matching error: no rows compared, so not matching",
            outcomes: &[StatementOutcome::MatchingError],
            list: nothing,
            review: nothing,
            expected_state: ResultState::SyntaxOnly,
            expected_translatable: 19,
        },
        FormStateTestCase {
            description: "a refusal Snowflake also refused to compile counts as a matching error",
            outcomes: &[StatementOutcome::MatchingRejection],
            list: nothing,
            review: nothing,
            expected_state: ResultState::SyntaxOnly,
            expected_translatable: 19,
        },
        FormStateTestCase {
            description: "rows beside a refusal Snowflake also refused to compile: not refused",
            outcomes: &[
                StatementOutcome::Matching,
                StatementOutcome::MatchingRejection,
            ],
            list: nothing,
            review: nothing,
            expected_state: ResultState::NoObligations,
            expected_translatable: 19,
        },
        FormStateTestCase {
            description: "types only: syntax only, never matching",
            outcomes: &[StatementOutcome::ShapeOnly],
            list: nothing,
            review: nothing,
            expected_state: ResultState::SyntaxOnly,
            expected_translatable: 19,
        },
        FormStateTestCase {
            description: "converts but nothing recorded: a missing receipt counts against the form",
            outcomes: &[StatementOutcome::UnrecordedTranslates],
            list: nothing,
            review: nothing,
            expected_state: ResultState::Refused,
            expected_translatable: 19,
        },
        FormStateTestCase {
            description: "a pending case beside a matching one still counts against the form",
            outcomes: &[
                StatementOutcome::Matching,
                StatementOutcome::UnrecordedTranslates,
            ],
            list: nothing,
            review: nothing,
            expected_state: ResultState::Refused,
            expected_translatable: 19,
        },
        FormStateTestCase {
            description: "a differing replay outranks a refusal",
            outcomes: &[
                StatementOutcome::Refused,
                StatementOutcome::Differs,
                StatementOutcome::Matching,
            ],
            list: nothing,
            review: nothing,
            expected_state: ResultState::Differs,
            expected_translatable: 19,
        },
        FormStateTestCase {
            description: "no recorded statement",
            outcomes: &[],
            list: nothing,
            review: nothing,
            expected_state: ResultState::Unmeasured,
            expected_translatable: 19,
        },
        FormStateTestCase {
            description: "listed and signed off: out of the denominator",
            outcomes: &[StatementOutcome::Refused],
            list,
            review: list_signoff,
            expected_state: ResultState::NotTranslatable,
            expected_translatable: 18,
        },
        FormStateTestCase {
            description: "listed without a sign-off: still counted",
            outcomes: &[],
            list,
            review: nothing,
            expected_state: ResultState::Unmeasured,
            expected_translatable: 19,
        },
    ];
    for test_case in test_cases {
        let statements = test_case
            .outcomes
            .iter()
            .enumerate()
            .map(|(index, outcome)| {
                statement(&format!("f.toml#c{index}"), *outcome, COUNT_IF_CONSTRUCTS)
            })
            .collect();
        let files = (
            LINKS,
            (test_case.list)(COUNT_IF),
            (test_case.review)(COUNT_IF),
        );

        let report =
            measure(statements, (files.0, &files.1, &files.2)).expect(test_case.description);

        let form = report
            .form_results
            .iter()
            .find(|form| form.id == COUNT_IF)
            .expect(test_case.description);
        assert_eq!(
            form.state, test_case.expected_state,
            "{}",
            test_case.description
        );
        assert_eq!(
            report.forms.translatable, test_case.expected_translatable,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_constructs_the_files_do_not_account_for_when_measuring_then_it_fails_closed() {
    let test_cases = [
        RefusalTestCase {
            description: "a node no link or no_form names",
            links: LINKS,
            constructs: &["node:select", "node:pivot"],
            expected_problem: "unmapped construct node:pivot in 1 statements",
        },
        RefusalTestCase {
            description: "a function the catalogue has no call form for",
            links: LINKS,
            constructs: &["fn:NOSUCH"],
            expected_problem: "unmapped construct fn:NOSUCH",
        },
        RefusalTestCase {
            description: "a link to a form the catalogue does not hold",
            links: "[[link]]\nconstructs = [\"node:select\"]\nforms = [\"sf.query.nosuch\"]\n",
            constructs: &["node:select"],
            expected_problem: "sf.query.nosuch is not a catalogued form",
        },
        RefusalTestCase {
            description: "a construct both linked and listed as naming no form",
            links: "[[link]]\nconstructs = [\"node:select\"]\nforms = [\"sf.query.select\"]\n\
                    [[no_form]]\nconstructs = [\"node:select\"]\nreason = \"r\"\n",
            constructs: &["node:select"],
            expected_problem: "node:select also links to forms",
        },
        RefusalTestCase {
            description: "a form linked only within a clause that a key also links",
            links: "[[link]]\nconstructs = [\"node:select\"]\nforms = [\"sf.query.select\"]\n\
                    [[within]]\nconstructs = [\"node:select\"]\nforms = [\"sf.query.select\"]\n",
            constructs: &["node:select"],
            expected_problem: "within node:select: sf.query.select also links by construct or citation",
        },
        RefusalTestCase {
            description: "a form linked only within a clause that its cited cases also credit",
            links: "[[link]]\nconstructs = [\"node:select\"]\nforms = [\"sf.query.select\"]\n\
                    [[within]]\nconstructs = [\"node:select\"]\nforms = [\"sf.functions.iff\"]\n\
                    [[cited_forms]]\nforms = [\"sf.functions.iff\"]\nreason = \"r\"\nconstructs = [\"node:column\"]\n",
            constructs: &["node:select"],
            expected_problem: "within node:select: sf.functions.iff also links by construct or citation",
        },
    ];
    for test_case in test_cases {
        let statements = vec![statement(
            "f.toml#c",
            StatementOutcome::Matching,
            test_case.constructs,
        )];

        let problems =
            measure(statements, (test_case.links, "", "")).expect_err(test_case.description);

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
fn given_a_signed_off_not_translatable_form_that_matches_when_measuring_then_it_fails() {
    let test_cases = [
        ListedMatchTestCase {
            description: "matching rows",
            outcome: StatementOutcome::Matching,
            expected_problem: "listed as not translatable, but f.toml#c translates",
        },
        ListedMatchTestCase {
            description: "a matching error",
            outcome: StatementOutcome::MatchingError,
            expected_problem: "listed as not translatable, but f.toml#c translates",
        },
    ];
    for test_case in test_cases {
        let statements = vec![statement(
            "f.toml#c",
            test_case.outcome,
            COUNT_IF_CONSTRUCTS,
        )];

        let problems = measure(
            statements,
            (LINKS, &list(COUNT_IF), &list_signoff(COUNT_IF)),
        )
        .expect_err(test_case.description);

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
fn given_functions_a_not_translatable_group_says_duckdb_lacks_when_measuring_then_each_the_catalogue_has_is_stale()
 {
    let test_cases = [
        AbsentFunctionTestCase {
            description: "a function DuckDB lacks",
            absent: &["sha512"],
            expected_stale: 0,
        },
        AbsentFunctionTestCase {
            description: "a function DuckDB has",
            absent: &["sha256"],
            expected_stale: 1,
        },
        AbsentFunctionTestCase {
            description: "two DuckDB has, compared without case, beside one it lacks",
            absent: &["farm_fingerprint", "MD5", "sha256"],
            expected_stale: 2,
        },
    ];
    for test_case in test_cases {
        let problems = measure(
            Vec::new(),
            (
                LINKS,
                &absent_list(COUNT_IF, test_case.absent),
                &absent_list_signoff(COUNT_IF, test_case.absent),
            ),
        )
        .err()
        .unwrap_or_default();

        let stale = problems
            .iter()
            .filter(|problem| problem.contains("review the reason again"))
            .count();
        let unsigned = problems
            .iter()
            .filter(|problem| problem.contains("not-translatable:hosted"))
            .count();
        assert_eq!(
            (stale, unsigned),
            (test_case.expected_stale, 0),
            "{}: {problems:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_two_construct_link_when_measuring_then_it_links_only_when_both_are_used() {
    let test_cases = [
        LinkTestCase {
            description: "IFF in a window: both IFF and the window link",
            refused_constructs: &["fn:IFF", "node:window_function"],
            expected_iff: (ResultState::Refused, 2),
            expected_top: ResultState::Refused,
            expected_blocked_forms: 2,
            expected_pending_forms: 1,
        },
        LinkTestCase {
            description: "IFF alone: only the function form links",
            refused_constructs: &["fn:IFF", "node:column"],
            expected_iff: (ResultState::Refused, 2),
            expected_top: ResultState::Unmeasured,
            expected_blocked_forms: 1,
            expected_pending_forms: 1,
        },
    ];
    for test_case in test_cases {
        let statements = vec![
            statement(
                "f.toml#plain",
                StatementOutcome::Matching,
                &["fn:IFF", "node:column"],
            ),
            statement(
                "f.toml#refused",
                StatementOutcome::Refused,
                test_case.refused_constructs,
            ),
            statement(
                "f.toml#column",
                StatementOutcome::Matching,
                &["node:column"],
            ),
            statement(
                "f.toml#pending",
                StatementOutcome::UnrecordedTranslates,
                &["fn:COUNT_IF"],
            ),
        ];

        let report = measure(statements, (LINKS, "", "")).expect(test_case.description);

        let state = |id: &str| {
            let form = report
                .form_results
                .iter()
                .find(|form| form.id == id)
                .expect(test_case.description);
            (form.state, form.statements)
        };
        assert_eq!(
            state(IFF),
            test_case.expected_iff,
            "{}",
            test_case.description
        );
        assert_eq!(
            state("sf.query.select.top").0,
            test_case.expected_top,
            "{}",
            test_case.description
        );
        assert_eq!(
            report.worklist[0].forms, test_case.expected_blocked_forms,
            "{}",
            test_case.description
        );
        assert_eq!(
            (
                report.statements.recorded,
                report.statements.matching,
                report.statements.unlinked
            ),
            (3, 2, 1),
            "{}",
            test_case.description
        );
        assert_eq!(
            report.unlinked_statements,
            ["f.toml#column"],
            "{}",
            test_case.description
        );
        let pending = report
            .worklist
            .iter()
            .find(|item| item.kind == "needs_receipt" && item.subject == "f.toml#pending")
            .map(|item| item.forms);
        assert_eq!(
            pending,
            Some(test_case.expected_pending_forms),
            "{}",
            test_case.description
        );
        assert_eq!(
            report.capture_statements,
            ["f.toml#pending"],
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_pending_case_refusing_one_construct_when_measuring_then_every_form_it_keys_counts_it() {
    let test_cases = [
        PendingRefusalTestCase {
            description: "a recorded refusal of COUNT_IF leaves IFF to its matching statement",
            outcome: StatementOutcome::Refused,
            constructs: &["fn:COUNT_IF", "fn:IFF"],
            refused: "fn:COUNT_IF",
            form: IFF,
            expected_state: ResultState::NoObligations,
        },
        PendingRefusalTestCase {
            description: "a pending refusal of COUNT_IF counts against IFF, which it also keys",
            outcome: StatementOutcome::UnrecordedRefused,
            constructs: &["fn:COUNT_IF", "fn:IFF"],
            refused: "fn:COUNT_IF",
            form: IFF,
            expected_state: ResultState::Refused,
        },
        PendingRefusalTestCase {
            description: "a pending refusal naming a form the statement does not key counts against that form too",
            outcome: StatementOutcome::UnrecordedRefused,
            constructs: &["fn:COUNT_IF"],
            refused: "node:select",
            form: SELECT,
            expected_state: ResultState::Refused,
        },
    ];
    for test_case in test_cases {
        let mut refusing = statement("f.toml#refusing", test_case.outcome, test_case.constructs);
        refusing.refused = vec![test_case.refused.to_owned()];
        let statements = vec![
            refusing,
            statement(
                "f.toml#iff",
                StatementOutcome::Matching,
                &["fn:IFF", "node:select"],
            ),
        ];

        let (state, _, _) = form_state(statements, test_case.form);

        assert_eq!(state, test_case.expected_state, "{}", test_case.description);
    }
}

#[test]
fn given_a_refusal_naming_one_construct_when_measuring_then_only_its_forms_are_refused() {
    let test_cases = [
        RefusedConstructTestCase {
            description: "names COUNT_IF: IFF and the query shell keep their own evidence, short only of obligations",
            refused: &["fn:COUNT_IF"],
            expected_count_if: ResultState::Refused,
            expected_iff: ResultState::NoObligations,
            expected_select: ResultState::NoObligations,
        },
        RefusedConstructTestCase {
            description: "the whole statement",
            refused: &["statement"],
            expected_count_if: ResultState::Refused,
            expected_iff: ResultState::Refused,
            expected_select: ResultState::Refused,
        },
        RefusedConstructTestCase {
            description: "a construct naming no form counts against every form, the query shell included",
            refused: &["node:column"],
            expected_count_if: ResultState::Refused,
            expected_iff: ResultState::Refused,
            expected_select: ResultState::Refused,
        },
        RefusedConstructTestCase {
            description: "a construct outside the measured SQL, such as an input column's type, still names its form",
            refused: &["node:select"],
            expected_count_if: ResultState::Unmeasured,
            expected_iff: ResultState::NoObligations,
            expected_select: ResultState::Refused,
        },
    ];
    for test_case in test_cases {
        let mut refused = statement(
            "f.toml#refused",
            StatementOutcome::Refused,
            &["fn:COUNT_IF", "fn:IFF", "node:column", "node:select"],
        );
        refused.refused = test_case
            .refused
            .iter()
            .map(|key| (*key).to_owned())
            .collect();
        let statements = vec![
            refused,
            statement(
                "f.toml#iff",
                StatementOutcome::Matching,
                &["fn:IFF", "node:select"],
            ),
        ];

        let count_if = form_state(statements.clone(), COUNT_IF);
        let iff = form_state(statements.clone(), IFF);
        let select = form_state(statements, SELECT);

        assert_eq!(
            count_if.0, test_case.expected_count_if,
            "{}",
            test_case.description
        );
        assert_eq!(iff.0, test_case.expected_iff, "{}", test_case.description);
        assert_eq!(
            select.0, test_case.expected_select,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_recording_of_an_environment_fault_when_measuring_then_only_the_called_function_is_charged()
 {
    const FAULT: Option<&str> = Some("the warehouse has not enabled a feature the case uses");
    let test_cases = [
        EnvironmentFaultTestCase {
            description: "an environment fault the receipt records charges COUNT_IF, and the query shell keeps its own evidence",
            outcome: StatementOutcome::Unproven,
            environment_fault: FAULT,
            constructs: COUNT_IF_CONSTRUCTS,
            expected_count_if: ResultState::Refused,
            expected_select: ResultState::NoObligations,
        },
        EnvironmentFaultTestCase {
            description: "a real divergence in a statement whose receipt names an environment fault still charges the query shell",
            outcome: StatementOutcome::Differs,
            environment_fault: FAULT,
            constructs: COUNT_IF_CONSTRUCTS,
            expected_count_if: ResultState::Differs,
            expected_select: ResultState::Differs,
        },
        EnvironmentFaultTestCase {
            description: "an unproven statement whose receipt records no environment fault still charges the query shell",
            outcome: StatementOutcome::Unproven,
            environment_fault: None,
            constructs: COUNT_IF_CONSTRUCTS,
            expected_count_if: ResultState::Refused,
            expected_select: ResultState::Refused,
        },
        EnvironmentFaultTestCase {
            description: "an environment fault in a statement calling no function charges every form it links",
            outcome: StatementOutcome::Unproven,
            environment_fault: FAULT,
            constructs: &["node:column", "node:select"],
            expected_count_if: ResultState::Unmeasured,
            expected_select: ResultState::Refused,
        },
    ];
    for test_case in test_cases {
        let mut recorded = statement("f.toml#fault", test_case.outcome, test_case.constructs);
        recorded.environment_fault = test_case.environment_fault.map(str::to_owned);
        let statements = vec![
            recorded,
            statement(
                "f.toml#iff",
                StatementOutcome::Matching,
                &["fn:IFF", "node:select"],
            ),
        ];

        let count_if = form_state(statements.clone(), COUNT_IF);
        let select = form_state(statements, SELECT);

        assert_eq!(
            count_if.0, test_case.expected_count_if,
            "{}",
            test_case.description
        );
        assert_eq!(
            select.0, test_case.expected_select,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_refusal_on_a_key_only_the_input_fixture_uses_when_measuring_then_the_key_names_its_own_form_not_the_query_s()
 {
    let test_cases = [
        FixtureRefusalTestCase {
            description: "the fixture's COUNT_IF is refused: COUNT_IF is charged, IFF keeps its own evidence",
            fixture: &["call:COUNT_IF", "fn:COUNT_IF"],
            expected_count_if: ResultState::Refused,
            expected_iff: ResultState::NoObligations,
        },
        FixtureRefusalTestCase {
            description: "a refused key the reader finds nowhere still counts against the query's forms",
            fixture: &[],
            expected_count_if: ResultState::Unmeasured,
            expected_iff: ResultState::Refused,
        },
    ];
    for test_case in test_cases {
        let mut refused = statement(
            "f.toml#fixture",
            StatementOutcome::DeclaredDivergence,
            &["fn:IFF", "node:select"],
        );
        refused.refused = vec!["fn:COUNT_IF".to_owned()];
        refused.fixture_constructs = test_case
            .fixture
            .iter()
            .map(|key| (*key).to_owned())
            .collect();
        let statements = vec![
            refused,
            statement(
                "f.toml#iff",
                StatementOutcome::Matching,
                &["fn:IFF", "node:select"],
            ),
        ];

        let count_if = form_state(statements.clone(), COUNT_IF);
        let iff = form_state(statements, IFF);

        assert_eq!(
            count_if.0, test_case.expected_count_if,
            "{}",
            test_case.description
        );
        assert_eq!(iff.0, test_case.expected_iff, "{}", test_case.description);
    }
}

#[test]
fn given_a_refusal_on_a_key_naming_no_form_when_measuring_then_the_statement_it_stopped_at_takes_it()
 {
    use ResultState::{NoObligations, Refused, Unmeasured};
    let test_cases = [
        RefusedStatementTestCase {
            description: "stopped at a setup statement of its own form: that form is charged, the statements under test count for nothing",
            stopped: Some((true, &["call:COUNT_IF", "fn:COUNT_IF", "node:column"])),
            expected_count_if: Refused,
            expected_iff: NoObligations,
            expected_select: NoObligations,
            expected_refused_in_setup: 1,
        },
        RefusedStatementTestCase {
            description: "stopped at a setup statement of no form of its own: the statements under test are charged",
            stopped: Some((true, &["node:column"])),
            expected_count_if: Unmeasured,
            expected_iff: Refused,
            expected_select: Refused,
            expected_refused_in_setup: 1,
        },
        RefusedStatementTestCase {
            description: "stopped at the statement under test: only its own form is charged",
            stopped: Some((false, &["node:select"])),
            expected_count_if: Unmeasured,
            expected_iff: NoObligations,
            expected_select: Refused,
            expected_refused_in_setup: 0,
        },
        RefusedStatementTestCase {
            description: "verify could not tell where it stopped: every form the statement links is charged",
            stopped: None,
            expected_count_if: Unmeasured,
            expected_iff: Refused,
            expected_select: Refused,
            expected_refused_in_setup: 0,
        },
    ];
    for test_case in test_cases {
        let mut refused = statement(
            "f.toml#effect",
            StatementOutcome::Refused,
            &["fn:IFF", "node:column", "node:select"],
        );
        refused.refused = vec!["node:column".to_owned()];
        refused.refused_statement = test_case.stopped.map(|(setup, keys)| RefusedStatement {
            setup,
            keys: strings(keys),
        });
        let statements = vec![
            refused,
            statement(
                "f.toml#iff",
                StatementOutcome::Matching,
                &["fn:IFF", "node:select"],
            ),
        ];

        let report = measure(statements, (LINKS, "", "")).expect("measures");
        let state = |id: &str| {
            report
                .form_results
                .iter()
                .find(|form| form.id == id)
                .expect("form")
                .state
        };

        assert_eq!(
            (state(COUNT_IF), state(IFF), state(SELECT)),
            (
                test_case.expected_count_if,
                test_case.expected_iff,
                test_case.expected_select
            ),
            "{}",
            test_case.description
        );
        assert_eq!(
            report.statements.refused_in_setup, test_case.expected_refused_in_setup,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_signed_result_when_measuring_then_only_a_linked_function_can_own_the_opt_in() {
    let test_cases = [
        SignedFunctionTestCase {
            description: "a signed result does not charge the grouping clause",
            function: Some("COUNT_IF"),
            constructs: &["fn:COUNT_IF", "clause:group_by"],
            expected_grouped: 0,
        },
        SignedFunctionTestCase {
            description: "multiple functions retain the full attribution",
            function: Some("COUNT_IF"),
            constructs: &["fn:IFF", "fn:COUNT_IF", "clause:group_by"],
            expected_grouped: 1,
        },
        SignedFunctionTestCase {
            description: "an absent function cannot narrow the statement",
            function: Some("UNKNOWN"),
            constructs: &["fn:COUNT_IF", "clause:group_by"],
            expected_grouped: 1,
        },
        SignedFunctionTestCase {
            description: "older statements without attribution charge every linked form",
            function: None,
            constructs: &["fn:COUNT_IF", "clause:group_by"],
            expected_grouped: 1,
        },
    ];
    for test_case in test_cases {
        let mut signed = statement(
            WITHIN_ULPS,
            StatementOutcome::MatchingWithOptIn,
            test_case.constructs,
        );
        signed.signed_result_function = test_case.function.map(str::to_owned);
        let exact = statement(COUNT_IF_CASE, StatementOutcome::Matching, &["fn:COUNT_IF"]);
        let obligations = obligation(1, &citing(COUNT_IF_CASE));
        let links = LINKS.replace("node:select", "clause:group_by");
        let report = measure_tolerant(vec![exact, signed], (&links, &obligations, ""), &[])
            .expect(test_case.description);
        let found = |id: &str| {
            report
                .form_results
                .iter()
                .find(|form| form.id == id)
                .expect("form")
        };
        assert_eq!(
            (found(COUNT_IF).state, found(SELECT).statements),
            (ResultState::MatchingWithOptIn, test_case.expected_grouped),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_statement_matching_within_ulps_when_measuring_then_it_counts_only_for_the_forms_its_tolerance_reaches()
 {
    use ResultState::{Matching, MatchingWithinUlps};
    let test_cases = [
        ToleranceTestCase {
            description: "IFF tolerant beside COUNT_IF: the within-ULP match counts for IFF alone",
            tolerance: &["fn:IFF"],
            within_ulps: &["fn:IFF", "fn:COUNT_IF"],
            exact: true,
            expected_count_if: (Matching, 1),
            expected_iff: 1,
        },
        ToleranceTestCase {
            description: "a ULP drift in COUNT_IF alone, no tolerance construct used: it still counts for COUNT_IF",
            tolerance: &["fn:IFF"],
            within_ulps: &["fn:COUNT_IF"],
            exact: true,
            expected_count_if: (MatchingWithinUlps, 2),
            expected_iff: 0,
        },
        ToleranceTestCase {
            description: "a policy with no tolerance: the within-ULP match counts for every form it links",
            tolerance: &[],
            within_ulps: &["fn:IFF", "fn:COUNT_IF"],
            exact: true,
            expected_count_if: (MatchingWithinUlps, 2),
            expected_iff: 1,
        },
        ToleranceTestCase {
            description: "COUNT_IF tolerant: it carries the within-ULP match and IFF does not",
            tolerance: &["fn:COUNT_IF"],
            within_ulps: &["fn:IFF", "fn:COUNT_IF"],
            exact: true,
            expected_count_if: (MatchingWithinUlps, 2),
            expected_iff: 0,
        },
        ToleranceTestCase {
            description: "both tolerant: both carry it",
            tolerance: &["fn:IFF", "fn:COUNT_IF"],
            within_ulps: &["fn:IFF", "fn:COUNT_IF"],
            exact: true,
            expected_count_if: (MatchingWithinUlps, 2),
            expected_iff: 1,
        },
        ToleranceTestCase {
            description: "COUNT_IF linked only by a within-ULP match charged to IFF: it stays unmeasured",
            tolerance: &["fn:IFF"],
            within_ulps: &["fn:IFF", "fn:COUNT_IF"],
            exact: false,
            expected_count_if: (ResultState::Unmeasured, 0),
            expected_iff: 1,
        },
    ];
    for test_case in test_cases {
        let mut statements = vec![statement(
            WITHIN_ULPS,
            StatementOutcome::MatchingWithinUlps,
            test_case.within_ulps,
        )];
        statements.extend(
            test_case
                .exact
                .then(|| statement(COUNT_IF_CASE, StatementOutcome::Matching, &["fn:COUNT_IF"])),
        );
        let obligations: String = test_case
            .exact
            .then(|| obligation(1, &citing(COUNT_IF_CASE)))
            .into_iter()
            .collect();

        let report = measure_tolerant(statements, (LINKS, &obligations, ""), test_case.tolerance)
            .expect(test_case.description);

        let found = |id: &str| {
            let form = report
                .form_results
                .iter()
                .find(|form| form.id == id)
                .expect("form");
            (form.state, form.statements)
        };
        assert_eq!(
            (found(COUNT_IF), found(IFF).1),
            (test_case.expected_count_if, test_case.expected_iff),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_tolerance_construct_calling_no_catalogued_form_when_measuring_then_it_fails_closed() {
    let test_cases = [
        ToleranceProblemTestCase {
            description: "a function the catalogue has no form for",
            tolerance: "fn:NOSUCH",
            expected_problem: "tolerance construct fn:NOSUCH calls no catalogued function form",
        },
        ToleranceProblemTestCase {
            description: "a construct that is no function call",
            tolerance: "node:select",
            expected_problem: "tolerance construct node:select calls no catalogued function form",
        },
    ];
    for test_case in test_cases {
        let statements = vec![statement(
            WITHIN_ULPS,
            StatementOutcome::MatchingWithinUlps,
            &["fn:COUNT_IF"],
        )];

        let problems = measure_tolerant(statements, (LINKS, "", ""), &[test_case.tolerance])
            .expect_err(test_case.description);

        assert_eq!(
            problems,
            vec![test_case.expected_problem.to_owned()],
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_policy_when_loading_its_tolerance_then_only_divergences_setting_ulps_name_constructs() {
    let test_cases = [
        PolicyToleranceTestCase {
            description: "a flat and a family tolerance, beside a divergence with none",
            policy: "[divergences.sin]\nconstructs = [\"fn:SIN\"]\nfloat64_ulps = 1\n\
                     [divergences.moments]\nconstructs = [\"fn:VAR_SAMP\", \"fn:STDDEV\"]\n\
                     [divergences.moments.float64_family_ulps]\nsmall = 1\n\
                     [divergences.upper]\nconstructs = [\"fn:UPPER\"]\n",
            expected_constructs: &["fn:SIN", "fn:STDDEV", "fn:VAR_SAMP"],
            expected_problem: "",
        },
        PolicyToleranceTestCase {
            description: "no divergences",
            policy: "[comparator]\nrow_order = \"exact\"\n",
            expected_constructs: &[],
            expected_problem: "",
        },
        PolicyToleranceTestCase {
            description: "a tolerance naming forms but no constructs",
            policy: "[divergences.wide]\nforms = [\"sf.functions.iff\"]\nfloat64_ulps = 1\n",
            expected_constructs: &[],
            expected_problem: "divergence wide sets a ULP tolerance or an estimate but names no constructs",
        },
    ];
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("directory");
        write(directory.path(), "policy.toml", test_case.policy);

        let (constructs, problem) = load_tolerance(&directory.path().join("policy.toml"))
            .map_or_else(
                |problems| (Vec::new(), problems.join("; ")),
                |policy| (policy.constructs.into_iter().collect(), String::new()),
            );

        assert_eq!(
            (
                constructs,
                problem.is_empty(),
                problem.ends_with(test_case.expected_problem)
            ),
            (
                test_case
                    .expected_constructs
                    .iter()
                    .map(|key| (*key).to_owned())
                    .collect::<Vec<String>>(),
                test_case.expected_problem.is_empty(),
                true
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_call_shapes_when_measuring_then_each_call_credits_only_its_own_form() {
    let test_cases = [
        CallShapeTestCase {
            description: "a windowed SUM beside a plain call of another function credits only the OVER form",
            constructs: &["fn:SUM", "call_over:SUM", "fn:IFF", "node:window_function"],
            expected_forms: &["sf.functions.sum-over"],
        },
        CallShapeTestCase {
            description: "a plain and a windowed SUM credit both forms",
            constructs: &[
                "fn:SUM",
                "call:SUM",
                "call_over:SUM",
                "node:window_function",
            ],
            expected_forms: &["sf.functions.sum", "sf.functions.sum-over"],
        },
        CallShapeTestCase {
            description: "a plain REGR_SYY never credits the window form the page prints without OVER",
            constructs: &["fn:REGR_SYY"],
            expected_forms: &[],
        },
        CallShapeTestCase {
            description: "a comma EXTRACT call never credits the FROM form",
            constructs: &["fn:EXTRACT"],
            expected_forms: &["sf.functions.extract"],
        },
        CallShapeTestCase {
            description: "FROM after the arguments does not make a keyword form",
            constructs: &["fn:NTH_VALUE", "call_over:NTH_VALUE"],
            expected_forms: &["sf.functions.nth-value"],
        },
        CallShapeTestCase {
            description: "a bare CURRENT_DATE credits the bare form only",
            constructs: &["fn:CURRENT_DATE", "call_bare:CURRENT_DATE"],
            expected_forms: &["sf.functions.current-date.syntax"],
        },
        CallShapeTestCase {
            description: "CURRENT_DATE() credits the call form only",
            constructs: &["fn:CURRENT_DATE"],
            expected_forms: &["sf.functions.current-date"],
        },
        CallShapeTestCase {
            description: "a plain PERCENTILE_CONT never credits the form whose WITHIN GROUP is required",
            constructs: &["fn:PERCENTILE_CONT"],
            expected_forms: &[],
        },
        CallShapeTestCase {
            description: "PERCENTILE_CONT before WITHIN GROUP credits the WITHIN GROUP form",
            constructs: &["fn:PERCENTILE_CONT", "call_within_group:PERCENTILE_CONT"],
            expected_forms: &["sf.functions.percentile-cont.by"],
        },
        CallShapeTestCase {
            description: "a plain LISTAGG credits the form whose WITHIN GROUP is optional",
            constructs: &["fn:LISTAGG"],
            expected_forms: &["sf.functions.listagg"],
        },
        CallShapeTestCase {
            description: "only STRING_AGG with ORDER BY among its arguments credits the ordered form",
            constructs: &["fn:STRING_AGG", "call_ordered:STRING_AGG"],
            expected_forms: &["sf.functions.string-agg-order-by"],
        },
        CallShapeTestCase {
            description: "a plain STRING_AGG never credits the ordered form",
            constructs: &["fn:STRING_AGG"],
            expected_forms: &[],
        },
        CallShapeTestCase {
            description: "a plain SUBSTRING never credits the SIMILAR form",
            constructs: &["fn:SUBSTRING"],
            expected_forms: &[],
        },
        CallShapeTestCase {
            description: "SUBSTRING with SIMILAR credits the SIMILAR form",
            constructs: &["fn:SUBSTRING", "call_similar:SUBSTRING"],
            expected_forms: &["sf.functions.substring-similar"],
        },
        CallShapeTestCase {
            description: "a window function without OVER never credits its form, though the page prints none",
            constructs: &["fn:RANK"],
            expected_forms: &[],
        },
        CallShapeTestCase {
            description: "a window function over a window credits its form",
            constructs: &["fn:RANK", "call_over:RANK", "node:window_function"],
            expected_forms: &["sf.functions.window.rank"],
        },
        CallShapeTestCase {
            description: "a plain call credits a form whose named argument is optional",
            constructs: &["fn:SEARCH"],
            expected_forms: &["sf.functions.search"],
        },
        CallShapeTestCase {
            description: "a call with named arguments credits a form whose named argument is optional",
            constructs: &["fn:SEARCH", "call_named:SEARCH"],
            expected_forms: &["sf.functions.search"],
        },
        CallShapeTestCase {
            description: "a plain call never credits a form whose named argument is required",
            constructs: &["fn:FLATTEN"],
            expected_forms: &[],
        },
        CallShapeTestCase {
            description: "a call with named arguments credits a form whose named argument is required",
            constructs: &["fn:FLATTEN", "call_named:FLATTEN"],
            expected_forms: &["sf.functions.flatten"],
        },
    ];
    for test_case in test_cases {
        let statements = vec![statement(
            "f.toml#c",
            StatementOutcome::Matching,
            test_case.constructs,
        )];

        let report = measure(statements, (LINKS, "", "")).expect(test_case.description);

        let credited: Vec<&str> = SHAPE_FORMS
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| {
                report
                    .form_results
                    .iter()
                    .any(|form| form.id == *id && form.statements > 0)
            })
            .collect();
        assert_eq!(
            credited, test_case.expected_forms,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_function_form_linked_within_a_clause_when_measuring_then_a_call_outside_it_never_credits_it()
 {
    let test_cases = [
        CallShapeTestCase {
            description: "a call outside the clause credits only the forms its name links everywhere",
            constructs: &["fn:IFF", "fn:COUNT_IF", "node:select"],
            expected_forms: &["sf.functions.count-if"],
        },
        CallShapeTestCase {
            description: "the same call in a statement using the clause credits the clause's form too",
            constructs: &[
                "fn:IFF",
                "fn:COUNT_IF",
                "node:select",
                "node:match_recognize",
            ],
            expected_forms: &["sf.functions.count-if", "sf.functions.iff"],
        },
    ];
    for test_case in test_cases {
        let statements = vec![statement(
            "f.toml#c",
            StatementOutcome::Matching,
            test_case.constructs,
        )];
        let links = format!("{LINKS}{WITHIN_LINKS}");

        let report = measure(statements, (&links, "", "")).expect(test_case.description);

        let credited: Vec<&str> = report
            .form_results
            .iter()
            .filter(|form| form.id.starts_with("sf.functions.") && form.statements > 0)
            .map(|form| form.id.as_str())
            .collect();
        assert_eq!(
            credited, test_case.expected_forms,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_statement_judged_on_a_microsecond_re_recording_when_measuring_then_both_bind_as_receipts()
 {
    const ARROW: &[u8] = b"arrow bytes";
    const OTHER: &[u8] = b"other arrow bytes";
    let test_cases = [
        MicrosecondReceiptTestCase {
            description: "both re-recordings hold the judged Arrow file",
            recorded: [Some(ARROW), Some(ARROW)],
            repeat_names: None,
            expected_problems: Vec::new(),
        },
        MicrosecondReceiptTestCase {
            description: "a missing repeat is a missing receipt, never a pass",
            recorded: [Some(ARROW), None],
            repeat_names: None,
            expected_problems: vec!["microseconds/repeats/", "missing microsecond receipt"],
        },
        MicrosecondReceiptTestCase {
            description: "a re-recording of other rows is a stale receipt",
            recorded: [Some(OTHER), Some(ARROW)],
            repeat_names: None,
            expected_problems: vec!["microseconds/results/", "stale microsecond receipt"],
        },
        MicrosecondReceiptTestCase {
            description: "metadata naming another Arrow file than its own is a stale receipt",
            recorded: [Some(ARROW), Some(ARROW)],
            repeat_names: Some(OTHER),
            expected_problems: vec!["microseconds/repeats/", "stale microsecond receipt"],
        },
    ];
    for test_case in test_cases {
        let problems = receipt_problems(ARROW, test_case.recorded, test_case.repeat_names);
        let found: Vec<&str> = test_case
            .expected_problems
            .iter()
            .copied()
            .filter(|fragment| problems.iter().any(|problem| problem.contains(fragment)))
            .collect();
        assert_eq!(
            (problems.len(), found),
            (
                test_case.expected_problems.len().min(1),
                test_case.expected_problems.clone()
            ),
            "{}: {problems:?}",
            test_case.description
        );
    }
}

#[test]
fn given_typed_calls_when_measuring_then_each_call_credits_only_the_forms_its_first_argument_fits()
{
    let test_cases = [
        TypedCallTestCase {
            outcome: StatementOutcome::Matching,
            constructs: BY_NAME,
            description: "a text call credits the text form, not the geometry form of the same name",
            calls: &[("LENGTH", &["TEXT"])],
            argument_types: LENGTH_TYPES,
            expected_forms: Ok(&["sf.functions.length"]),
        },
        TypedCallTestCase {
            outcome: StatementOutcome::Matching,
            constructs: BY_NAME,
            description: "a geometry call credits only the geometry form",
            calls: &[("LENGTH", &["LSEG"])],
            argument_types: LENGTH_TYPES,
            expected_forms: Ok(&["sf.functions.length-geometry"]),
        },
        TypedCallTestCase {
            outcome: StatementOutcome::Matching,
            constructs: BY_NAME,
            description: "a text and a geometry call credit both forms",
            calls: &[("LENGTH", &["VARCHAR"]), ("LENGTH", &["LSEG"])],
            argument_types: LENGTH_TYPES,
            expected_forms: Ok(&["sf.functions.length", "sf.functions.length-geometry"]),
        },
        TypedCallTestCase {
            outcome: StatementOutcome::Matching,
            constructs: BY_NAME,
            description: "a text call with two arguments fits neither one-argument form",
            calls: &[("LENGTH", &["TEXT", "INT4"])],
            argument_types: LENGTH_TYPES,
            expected_forms: Ok(&[]),
        },
        TypedCallTestCase {
            outcome: StatementOutcome::Matching,
            constructs: BY_NAME,
            description: "a call of a family no form lists credits neither",
            calls: &[("LENGTH", &["INT4"])],
            argument_types: LENGTH_TYPES,
            expected_forms: Ok(&[]),
        },
        TypedCallTestCase {
            outcome: StatementOutcome::Matching,
            constructs: BY_NAME,
            description: "a statement recording no LENGTH call links by name, as before",
            calls: &[("UPPER", &["TEXT"])],
            argument_types: LENGTH_TYPES,
            expected_forms: Ok(&["sf.functions.length", "sf.functions.length-geometry"]),
        },
        TypedCallTestCase {
            outcome: StatementOutcome::Matching,
            constructs: BY_NAME,
            description: "without argument types, a call both forms' arity fits is ambiguous and credits neither",
            calls: &[("LENGTH", &["TEXT"])],
            argument_types: "",
            expected_forms: Ok(&[]),
        },
        TypedCallTestCase {
            outcome: StatementOutcome::Matching,
            constructs: BY_NAME,
            description: "a form the file does not list links by name beside a listed one",
            calls: &[("LENGTH", &["TEXT"])],
            argument_types: "[[form]]\nid = \"sf.functions.length-geometry\"\nfirst = [\"LSEG\"]\n",
            expected_forms: Ok(&["sf.functions.length"]),
        },
        TypedCallTestCase {
            outcome: StatementOutcome::Matching,
            constructs: BY_NAME,
            description: "argument types of an uncatalogued form",
            calls: &[],
            argument_types: "[[form]]\nid = \"sf.functions.lenght\"\nfirst = [\"TEXT\"]\n",
            expected_forms: Err("sf.functions.lenght is no catalogued function form"),
        },
        TypedCallTestCase {
            outcome: StatementOutcome::Matching,
            constructs: BY_NAME,
            description: "a form listed with no family",
            calls: &[],
            argument_types: "[[form]]\nid = \"sf.functions.length\"\nfirst = []\n",
            expected_forms: Err("sf.functions.length needs its first argument's families"),
        },
        TypedCallTestCase {
            outcome: StatementOutcome::Refused,
            constructs: BY_NAME,
            description: "a refused statement's typed call counts against its own overload only",
            calls: &[("LENGTH", &["TEXT"])],
            argument_types: LENGTH_TYPES,
            expected_forms: Ok(&["sf.functions.length"]),
        },
        TypedCallTestCase {
            outcome: StatementOutcome::Refused,
            constructs: SPELLED,
            description: "a refused keyword spelling's typed call counts against its own overload only",
            calls: &[("LENGTH", &["TEXT"])],
            argument_types: LENGTH_TYPES,
            expected_forms: Ok(&["sf.functions.length"]),
        },
        TypedCallTestCase {
            outcome: StatementOutcome::DeclaredDivergence,
            constructs: SPELLED,
            description: "a diverged keyword spelling counts against its own overload only",
            calls: &[("LENGTH", &["LSEG"])],
            argument_types: LENGTH_TYPES,
            expected_forms: Ok(&["sf.functions.length-geometry"]),
        },
        TypedCallTestCase {
            outcome: StatementOutcome::MatchingError,
            constructs: SPELLED,
            description: "a keyword spelling raising for a wrong-kind call still reaches every form it links",
            calls: &[("LENGTH", &["INT4"])],
            argument_types: LENGTH_TYPES,
            expected_forms: Ok(&["sf.functions.length", "sf.functions.length-geometry"]),
        },
        TypedCallTestCase {
            outcome: StatementOutcome::Differs,
            constructs: SPELLED,
            description: "a differing keyword spelling still counts against every form it links",
            calls: &[("LENGTH", &["TEXT"])],
            argument_types: LENGTH_TYPES,
            expected_forms: Ok(&["sf.functions.length", "sf.functions.length-geometry"]),
        },
    ];

    for test_case in test_cases {
        let credited = typed_credits(
            (test_case.outcome, test_case.constructs),
            test_case.calls,
            test_case.argument_types,
        );

        assert_eq!(
            credited.as_deref().map_err(|problems| problems.join("\n")),
            test_case
                .expected_forms
                .map_err(|problem| format!("argument types: {problem}")),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_corrected_form_when_recording_the_baseline_then_it_holds_the_entry_only_once_signed() {
    const COUNT_IF: &str = "sf.functions.count-if";
    let test_cases = [
        CorrectedFormBaselineTestCase {
            description: "a signed entry is held",
            review: corrected_signoff(COUNT_IF),
            expected_held: true,
        },
        CorrectedFormBaselineTestCase {
            description: "an unsigned entry is not",
            review: String::new(),
            expected_held: false,
        },
        CorrectedFormBaselineTestCase {
            description: "a sign-off of the entry with another head state is not current",
            review: corrected_signoff(COUNT_IF).replace(
                &sha256(&format!(
                    "{COUNT_IF}\nMatching\nRefused\nits statements took the other overload"
                )),
                &sha256(&format!(
                    "{COUNT_IF}\nMatching\nNotTranslatable\nits statements took the other overload"
                )),
            ),
            expected_held: false,
        },
    ];
    for test_case in test_cases {
        let report = measure_with(
            Vec::new(),
            (LINKS, "", &test_case.review),
            &[("corrected-forms.toml", &corrected(COUNT_IF))],
        )
        .unwrap_or_else(|problems| panic!("{}: {problems:?}", test_case.description));

        assert_eq!(
            !results_baseline(&report).corrected_forms.is_empty(),
            test_case.expected_held,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_retired_statements_when_recording_the_baseline_then_it_holds_only_signed_keys_and_refuses_a_malformed_list()
 {
    const KEY: &str = "translation/functions/a.toml#t001";
    let test_cases = [
        RetiredStatementBaselineTestCase {
            description: "a signed entry is held",
            listed: retired(KEY),
            review: retired_signoff(KEY),
            expected_retired: Ok(vec![KEY]),
        },
        RetiredStatementBaselineTestCase {
            description: "an unsigned entry is not",
            listed: retired(KEY),
            review: String::new(),
            expected_retired: Ok(Vec::new()),
        },
        RetiredStatementBaselineTestCase {
            description: "a sign-off of another reason is not current",
            listed: retired(KEY).replace("another key", "a new key"),
            review: retired_signoff(KEY),
            expected_retired: Ok(Vec::new()),
        },
        RetiredStatementBaselineTestCase {
            description: "a key listed twice",
            listed: retired(KEY).repeat(2),
            review: retired_signoff(KEY),
            expected_retired: Err(vec![
                "retired statements: translation/functions/a.toml#t001 is listed twice",
            ]),
        },
        RetiredStatementBaselineTestCase {
            description: "an entry without its reason",
            listed: format!("[[retired]]\nkey = \"{KEY}\"\nreason = \" \"\n"),
            review: String::new(),
            expected_retired: Err(vec![
                "retired statements: \"translation/functions/a.toml#t001\" needs its key and a reason",
            ]),
        },
    ];
    for test_case in test_cases {
        let held = measure_with(
            Vec::new(),
            (LINKS, "", &test_case.review),
            &[("retired-statements.toml", &test_case.listed)],
        )
        .map(|report| results_baseline(&report).retired_statements);

        assert_eq!(
            held,
            test_case
                .expected_retired
                .map(|keys| keys.into_iter().map(str::to_owned).collect())
                .map_err(|problems| problems.into_iter().map(str::to_owned).collect()),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_not_translatable_group_when_recording_the_baseline_then_it_lists_the_group_s_forms_only_once_signed()
 {
    let test_cases = [
        NotTranslatableBaselineTestCase {
            description: "a signed group lists its form",
            review: list_signoff(COUNT_IF),
            expected_listed: BTreeMap::from([(COUNT_IF.to_owned(), "hosted".to_owned())]),
        },
        NotTranslatableBaselineTestCase {
            description: "an unsigned group lists nothing",
            review: String::new(),
            expected_listed: BTreeMap::new(),
        },
    ];
    for test_case in test_cases {
        let report = measure(Vec::new(), (LINKS, &list(COUNT_IF), &test_case.review))
            .unwrap_or_else(|problems| panic!("{}: {problems:?}", test_case.description));

        assert_eq!(
            results_baseline(&report).not_translatable,
            test_case.expected_listed,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_calls_as_written_when_measuring_then_each_credits_only_the_forms_its_argument_count_fits()
{
    let test_cases = [
        ArityTestCase {
            description: "an aggregate MIN of one argument credits the aggregate form, not the scalar one",
            forms: MIN_FORMS,
            calls: &[("MIN", 1, true)],
            expected_forms: &["sf.functions.min-aggregate"],
            expected_ambiguous: &[],
            expected_unfitted: &[],
        },
        ArityTestCase {
            description: "a scalar MIN of three arguments credits the scalar form, not the aggregate one",
            forms: MIN_FORMS,
            calls: &[("MIN", 3, true)],
            expected_forms: &["sf.functions.min-scalar"],
            expected_ambiguous: &[],
            expected_unfitted: &[],
        },
        ArityTestCase {
            description: "DATETIME without a modifier credits DATETIME, not the modifiers form",
            forms: DATETIME_FORMS,
            calls: &[("DATETIME", 1, true)],
            expected_forms: &["sf.functions.datetime"],
            expected_ambiguous: &[],
            expected_unfitted: &[],
        },
        ArityTestCase {
            description: "DATETIME with one modifier fits both forms, so it is ambiguous and credits neither",
            forms: DATETIME_FORMS,
            calls: &[("DATETIME", 2, true)],
            expected_forms: &[],
            expected_ambiguous: &["DATETIME/2"],
            expected_unfitted: &[],
        },
        ArityTestCase {
            description: "a Databricks DATE_ADD of two arguments credits the days form",
            forms: DATE_ADD_FORMS,
            calls: &[("DATE_ADD", 2, true)],
            expected_forms: &["sf.functions.date-add"],
            expected_ambiguous: &[],
            expected_unfitted: &[],
        },
        ArityTestCase {
            description: "a Databricks DATE_ADD of three arguments credits the unit form; its parsed call outranks a shape of two",
            forms: DATE_ADD_FORMS,
            calls: &[("DATE_ADD", 3, true), ("DATE_ADD", 2, false)],
            expected_forms: &["sf.functions.date-add3"],
            expected_ambiguous: &[],
            expected_unfitted: &[],
        },
        ArityTestCase {
            description: "a call of one argument fits a grammar whose `, ...` repeats that argument",
            forms: HASH_FORMS,
            calls: &[("HASH", 1, true)],
            expected_forms: &["sf.functions.hash"],
            expected_ambiguous: &[],
            expected_unfitted: &[],
        },
        ArityTestCase {
            description: "a parsed call whose count the grammar does not take credits nothing",
            forms: DATEADD_FORMS,
            calls: &[("DATEADD", 2, true)],
            expected_forms: &[],
            expected_ambiguous: &[],
            expected_unfitted: &["DATEADD/2"],
        },
        ArityTestCase {
            description: "a rule's shape is never checked for its count, so it still credits the form",
            forms: DATEADD_FORMS,
            calls: &[("DATEADD", 2, false)],
            expected_forms: &["sf.functions.dateadd"],
            expected_ambiguous: &[],
            expected_unfitted: &[],
        },
        ArityTestCase {
            description: "a rule's shape both forms fit credits both, never ambiguous",
            forms: MIN_FORMS,
            calls: &[("MIN", 5, false)],
            expected_forms: &["sf.functions.min-aggregate", "sf.functions.min-scalar"],
            expected_ambiguous: &[],
            expected_unfitted: &[],
        },
    ];

    for test_case in test_cases {
        let (forms, ambiguous, unfitted) = arity_credits(test_case.forms, test_case.calls);

        assert_eq!(
            (forms.as_slice(), ambiguous, unfitted),
            (
                test_case.expected_forms,
                strings(test_case.expected_ambiguous),
                strings(test_case.expected_unfitted)
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_unfitted_cases_list_when_measuring_then_it_must_name_exactly_the_cases_whose_calls_fit_no_count_of_their_form()
 {
    const LISTED: &str = "[[case]]\nform = \"sf.functions.dateadd\"\n\
        case = \"cases/translation/functions/dateadd.toml#t1\"\n";
    const INTERVAL_LINK: &str =
        "[[link]]\nconstructs = [\"node:interval\"]\nforms = [\"sf.functions.dateadd\"]\n";
    const EXTRA: &str = "[[case]]\nform = \"sf.functions.dateadd\"\n\
        case = \"cases/translation/functions/dateadd.toml#t2\"\n";
    let test_cases = [
        UnfittedCaseTestCase {
            description: "a case whose call fits its form's argument count is not unfitted",
            calls: &[("DATEADD", 3)],
            constructs: &[],
            links: "",
            listed: "",
            expected_problems: &[],
        },
        UnfittedCaseTestCase {
            description: "a listed case whose call fits none of its form's counts holds",
            calls: &[("DATEADD", 2)],
            constructs: &[],
            links: "",
            listed: LISTED,
            expected_problems: &[],
        },
        UnfittedCaseTestCase {
            description: "an unfitted case the list lacks fails the measure",
            calls: &[("DATEADD", 2)],
            constructs: &[],
            links: "",
            listed: "",
            expected_problems: &[
                "unfitted case sf.functions.dateadd cases/translation/functions/dateadd.toml#t1: its calls fit none",
            ],
        },
        UnfittedCaseTestCase {
            description: "a case whose call misfits but which reaches its form through a link is not unfitted",
            calls: &[("DATEADD", 2)],
            constructs: &["node:interval"],
            links: INTERVAL_LINK,
            listed: "",
            expected_problems: &[],
        },
        UnfittedCaseTestCase {
            description: "a stale list, missing the unfitted case and naming another, fails on both",
            calls: &[("DATEADD", 2)],
            constructs: &[],
            links: "",
            listed: EXTRA,
            expected_problems: &[
                "unfitted case sf.functions.dateadd cases/translation/functions/dateadd.toml#t1: its calls fit none",
                "unfitted case sf.functions.dateadd cases/translation/functions/dateadd.toml#t2: the measure does not find it",
            ],
        },
        UnfittedCaseTestCase {
            description: "a listed case whose call now fits fails the measure",
            calls: &[("DATEADD", 3)],
            constructs: &[],
            links: "",
            listed: LISTED,
            expected_problems: &[
                "unfitted case sf.functions.dateadd cases/translation/functions/dateadd.toml#t1: the measure does not find it",
            ],
        },
    ];

    for test_case in test_cases {
        let problems = unfitted_problems(
            DATEADD_FORMS[0],
            (test_case.calls, test_case.constructs, test_case.links),
            test_case.listed,
        );

        assert_eq!(
            problems.len(),
            test_case.expected_problems.len(),
            "{}: {problems:?}",
            test_case.description
        );
        for (problem, expected) in problems.iter().zip(test_case.expected_problems) {
            assert!(
                problem.starts_with(expected),
                "{}: {problem}",
                test_case.description
            );
        }
    }
}

#[test]
fn given_a_form_an_estimate_reaches_when_measuring_then_it_matches_only_within_the_estimate_once_one_differs()
 {
    use StatementOutcome::{MatchingWithinEstimate, MatchingWithinUlps};
    let test_cases = [
        EstimateFormTestCase {
            description: "only exact matches: no case shows the estimate differing, so its requirement is unmet",
            others: &[],
            expected_state: ResultState::UnmetObligations,
        },
        EstimateFormTestCase {
            description: "one estimate differing within its bound: matching within the estimate, never matching",
            others: &[MatchingWithinEstimate],
            expected_state: ResultState::MatchingWithinEstimate,
        },
        EstimateFormTestCase {
            description: "within the estimate wins over within ULPs",
            others: &[MatchingWithinEstimate, MatchingWithinUlps],
            expected_state: ResultState::MatchingWithinEstimate,
        },
    ];
    for test_case in test_cases {
        let mut statements = vec![statement(
            COUNT_IF_CASE,
            StatementOutcome::Matching,
            &["fn:COUNT_IF"],
        )];
        for (number, outcome) in test_case.others.iter().enumerate() {
            let reference = format!("translation/functions/count-if.toml#t{:03}", number + 2);
            statements.push(statement(&reference, *outcome, &["fn:COUNT_IF"]));
        }

        let report = measure_estimated(
            statements,
            (LINKS, &obligation(1, &citing(COUNT_IF_CASE)), ""),
            (&["fn:COUNT_IF"], &["fn:COUNT_IF"]),
        )
        .expect(test_case.description);

        let form = report
            .form_results
            .iter()
            .find(|form| form.id == COUNT_IF)
            .expect("form");
        assert_eq!(
            form.state, test_case.expected_state,
            "{}",
            test_case.description
        );
        assert_eq!(
            form.unmet_obligations
                .contains(&format!("{COUNT_IF}.estimate-differs")),
            test_case.expected_state == ResultState::UnmetObligations,
            "{}",
            test_case.description
        );
    }
}
