use crate::results::models::StatementOutcome;
use crate::results::tests::helpers::{
    DML_EFFECT_OBLIGATION, dml_form_statements, effect_receipt_problems_after, parameters_restated,
    probe_dropped, probe_file_changed, probes_restated, receipt_dry_run_held, receipt_executed,
    receipt_kept, receipt_removed, returned_file_changed, returned_kept, setup_restated,
    statements_restated,
};
use crate::results::tests::test_types::{EffectFormTestCase, EffectReceiptTestCase};

#[test]
fn given_an_effect_statement_when_binding_its_receipt_then_only_a_fresh_one_of_its_case_binds() {
    let test_cases = [
        EffectReceiptTestCase {
            description: "a receipt naming the case's parts and probe files binds",
            change: receipt_kept,
            expected_problem: None,
        },
        EffectReceiptTestCase {
            description: "a receipt from executing the case binds",
            change: receipt_executed,
            expected_problem: None,
        },
        EffectReceiptTestCase {
            description: "a receipt from a dry run of a held statement shows no effect: it fails",
            change: receipt_dry_run_held,
            expected_problem: Some("comes from a dry run"),
        },
        EffectReceiptTestCase {
            description: "a cited effect case with no readable receipt fails",
            change: receipt_removed,
            expected_problem: Some("e001"),
        },
        EffectReceiptTestCase {
            description: "other statements: stale",
            change: statements_restated,
            expected_problem: Some("names other statements"),
        },
        EffectReceiptTestCase {
            description: "another setup: stale",
            change: setup_restated,
            expected_problem: Some("names other setup"),
        },
        EffectReceiptTestCase {
            description: "other session parameters: stale",
            change: parameters_restated,
            expected_problem: Some("names other session parameters"),
        },
        EffectReceiptTestCase {
            description: "other probes: stale",
            change: probes_restated,
            expected_problem: Some("names other probes"),
        },
        EffectReceiptTestCase {
            description: "a probe fewer than the case fails",
            change: probe_dropped,
            expected_problem: Some("1 statements and 0 probes, the case has 1 and 1"),
        },
        EffectReceiptTestCase {
            description: "a probe file other than the one it names: stale",
            change: probe_file_changed,
            expected_problem: Some("e.p0.after.arrow is not the file it names"),
        },
        EffectReceiptTestCase {
            description: "the rows a statement returned, in the file the receipt names, bind",
            change: returned_kept,
            expected_problem: None,
        },
        EffectReceiptTestCase {
            description: "a returned-rows file other than the one it names: stale",
            change: returned_file_changed,
            expected_problem: Some("e.s0.arrow is not the file it names"),
        },
    ];
    for test_case in test_cases {
        let problems = effect_receipt_problems_after(test_case.change);
        let named: Vec<bool> = problems
            .iter()
            .map(|problem| {
                test_case
                    .expected_problem
                    .is_some_and(|fragment| problem.contains(fragment))
            })
            .collect();
        assert_eq!(
            named,
            test_case
                .expected_problem
                .map(|_| true)
                .into_iter()
                .collect::<Vec<bool>>(),
            "{}: {problems:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_statement_form_when_measuring_then_only_an_effect_statement_counts_where_it_declares_effects()
 {
    let test_cases = [
        EffectFormTestCase {
            description: "a pending INSERT without a receipt cannot prove the effect",
            effect: false,
            outcome: StatementOutcome::UnrecordedTranslates,
            obligations: DML_EFFECT_OBLIGATION,
            expected_statements: 0,
        },
        EffectFormTestCase {
            description: "an effect statement linked to a form declaring effects counts",
            effect: true,
            outcome: StatementOutcome::Matching,
            obligations: DML_EFFECT_OBLIGATION,
            expected_statements: 1,
        },
        EffectFormTestCase {
            description: "a query statement linked to a form declaring effects leaves it unmeasured",
            effect: false,
            outcome: StatementOutcome::Matching,
            obligations: DML_EFFECT_OBLIGATION,
            expected_statements: 0,
        },
        EffectFormTestCase {
            description: "a query statement linked to a form declaring no effects counts as before",
            effect: false,
            outcome: StatementOutcome::Matching,
            obligations: "",
            expected_statements: 1,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            dml_form_statements(test_case.effect, test_case.outcome, test_case.obligations),
            test_case.expected_statements,
            "{}",
            test_case.description
        );
    }
}
