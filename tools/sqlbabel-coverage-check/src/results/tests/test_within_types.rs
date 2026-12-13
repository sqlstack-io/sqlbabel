use crate::results::models::{RecordedCall, RecordedStatement, ResultState, StatementOutcome};
use crate::results::tests::helpers::{LINKS, greatest_call, measure_greatest, statement};
use crate::results::tests::test_types::{
    CallTypesTestCase, MixedTypesTestCase, TypedRefusalTestCase, TypedWithinTestCase,
    WithinTypesLoadTestCase,
};

/// GREATEST's date form linked by name only over DATE or TIMESTAMP columns.
const DATE_WITHIN: &str = "[[within]]\ncolumn_types = [\"cast:TIMESTAMP\", \"cast:DATE\"]\nforms = [\"sf.functions.greatest-date\"]\n";

/// GREATEST's number form linked by name only over NUMBER columns.
const NUMBER_WITHIN: &str =
    "[[within]]\ncolumn_types = [\"cast:NUMBER\"]\nforms = [\"sf.functions.greatest\"]\n";

/// GREATEST's date form, its calls taking an INTERVAL besides its date.
const INTERVAL_DATE_WITHIN: &str = "[[within]]\ncolumn_types = [\"cast:TIMESTAMP\", \"cast:DATE\"]\nother_argument_types = [\"INTERVAL\"]\nforms = [\"sf.functions.greatest-date\"]\n";

/// GREATEST's number form, its calls taking an INTERVAL besides its number.
const INTERVAL_NUMBER_WITHIN: &str = "[[within]]\ncolumn_types = [\"cast:NUMBER\"]\nother_argument_types = [\"INTERVAL\"]\nforms = [\"sf.functions.greatest\"]\n";

#[test]
fn given_within_column_types_when_measuring_then_a_call_reaches_only_its_columns_type_forms_and_otherwise_links_as_before()
 {
    use ResultState::{NoObligations, Refused};
    use StatementOutcome::{Matching, Refused as Refusal};
    let both = &[
        ("sf.functions.greatest", NoObligations),
        ("sf.functions.greatest-date", NoObligations),
    ];
    let test_cases = [
        TypedWithinTestCase {
            withins: &[DATE_WITHIN, NUMBER_WITHIN],
            description: "a NUMBER column narrows the match to the number form",
            outcome: Matching,
            refused: &[],
            column_types: &["cast:NUMBER"],
            expected_forms: &[("sf.functions.greatest", NoObligations)],
        },
        TypedWithinTestCase {
            withins: &[DATE_WITHIN, NUMBER_WITHIN],
            description: "a DATE column narrows the match to the date form",
            outcome: Matching,
            refused: &[],
            column_types: &["cast:DATE"],
            expected_forms: &[("sf.functions.greatest-date", NoObligations)],
        },
        TypedWithinTestCase {
            withins: &[DATE_WITHIN, NUMBER_WITHIN],
            description: "a refusal over a DATE column still refuses its own type's form, and only that one",
            outcome: Refusal,
            refused: &["fn:GREATEST"],
            column_types: &["cast:DATE"],
            expected_forms: &[("sf.functions.greatest-date", Refused)],
        },
        TypedWithinTestCase {
            withins: &[DATE_WITHIN, NUMBER_WITHIN],
            description: "a statement recording no column types links the name as before",
            outcome: Matching,
            refused: &[],
            column_types: &[],
            expected_forms: both,
        },
        TypedWithinTestCase {
            withins: &[DATE_WITHIN, NUMBER_WITHIN],
            description: "a refusal recording no column types still refuses every form of the name",
            outcome: Refusal,
            refused: &["fn:GREATEST"],
            column_types: &[],
            expected_forms: &[
                ("sf.functions.greatest", Refused),
                ("sf.functions.greatest-date", Refused),
            ],
        },
        TypedWithinTestCase {
            withins: &[DATE_WITHIN],
            description: "a DATE column still reaches the form no entry gives types",
            outcome: Matching,
            refused: &[],
            column_types: &["cast:DATE"],
            expected_forms: both,
        },
        TypedWithinTestCase {
            withins: &[DATE_WITHIN, NUMBER_WITHIN],
            description: "a column type no entry names links the name as before",
            outcome: Matching,
            refused: &[],
            column_types: &["cast:BOOLEAN"],
            expected_forms: both,
        },
    ];
    for test_case in test_cases {
        let statements = vec![RecordedStatement {
            calls: greatest_call(test_case.column_types),
            refused: test_case
                .refused
                .iter()
                .map(|key| (*key).to_owned())
                .collect(),
            column_types: test_case
                .column_types
                .iter()
                .map(|key| vec![(*key).to_owned()])
                .collect(),
            ..statement(
                "f.toml#c",
                test_case.outcome,
                &["fn:GREATEST", "node:select"],
            )
        }];
        let links = format!("{LINKS}{}", test_case.withins.concat());

        let report = measure_greatest(statements, &links).expect("measures");

        let reached: Vec<(&str, ResultState)> = report
            .form_results
            .iter()
            .filter(|form| form.id.starts_with("sf.functions.greatest") && form.statements > 0)
            .map(|form| (form.id.as_str(), form.state))
            .collect();
        assert_eq!(
            reached, test_case.expected_forms,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_date_refusal_beside_a_number_match_when_measuring_then_column_types_free_the_number_form_from_the_refusal()
 {
    let test_cases = [
        TypedRefusalTestCase {
            description: "without column types the date refusal reaches the number form by name",
            withins: &[],
            expected_number_form: Some((ResultState::Refused, 2)),
        },
        TypedRefusalTestCase {
            description: "with them the number form counts only its own matching statement",
            withins: &[DATE_WITHIN, NUMBER_WITHIN],
            expected_number_form: Some((ResultState::NoObligations, 1)),
        },
    ];
    for test_case in test_cases {
        let statements = vec![
            RecordedStatement {
                calls: greatest_call(&["cast:NUMBER"]),
                column_types: vec![vec!["cast:NUMBER".to_owned()]],
                ..statement(
                    "n.toml#c",
                    StatementOutcome::Matching,
                    &["fn:GREATEST", "node:select"],
                )
            },
            RecordedStatement {
                refused: vec!["fn:GREATEST".to_owned()],
                calls: greatest_call(&["cast:DATE"]),
                column_types: vec![vec!["cast:DATE".to_owned()]],
                ..statement(
                    "d.toml#c",
                    StatementOutcome::Refused,
                    &["fn:GREATEST", "node:select"],
                )
            },
        ];
        let links = format!("{LINKS}{}", test_case.withins.concat());

        let report = measure_greatest(statements, &links).expect("measures");

        let number_form = report
            .form_results
            .iter()
            .find(|form| form.id == "sf.functions.greatest")
            .map(|form| (form.state, form.statements));
        assert_eq!(
            number_form, test_case.expected_number_form,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_within_column_types_when_loading_then_each_must_be_a_type_key() {
    let test_cases = [
        WithinTypesLoadTestCase {
            description: "a type key loads",
            within: "column_types = [\"cast:DATE\"]\nforms = [\"sf.functions.greatest\"]\n",
            expected_problem: None,
        },
        WithinTypesLoadTestCase {
            description: "a construct key of another kind is not a type key",
            within: "column_types = [\"node:select\"]\nforms = [\"sf.functions.greatest\"]\n",
            expected_problem: Some("within node:select: node:select is not a type key"),
        },
        WithinTypesLoadTestCase {
            description: "the type prefix without a type is not a type key",
            within: "column_types = [\"cast:\"]\nforms = [\"sf.functions.greatest\"]\n",
            expected_problem: Some("within cast:: cast: is not a type key"),
        },
        WithinTypesLoadTestCase {
            description: "a form two entries with column types name is rejected, as either could narrow it",
            within: "column_types = [\"cast:NUMBER\"]\nforms = [\"sf.functions.greatest\"]\n\n[[within]]\ncolumn_types = [\"cast:BOOLEAN\"]\nforms = [\"sf.functions.greatest\"]\n",
            expected_problem: Some(
                "within cast:BOOLEAN: sf.functions.greatest is in another entry with column types",
            ),
        },
        WithinTypesLoadTestCase {
            description: "a form one entry with column types and one with constructs name loads",
            within: "column_types = [\"cast:NUMBER\"]\nforms = [\"sf.functions.greatest\"]\n\n[[within]]\nconstructs = [\"node:select\"]\nforms = [\"sf.functions.greatest\"]\n",
            expected_problem: None,
        },
        WithinTypesLoadTestCase {
            description: "other argument types without column types narrow nothing",
            within: "constructs = [\"node:select\"]\nother_argument_types = [\"INTERVAL\"]\nforms = [\"sf.functions.greatest\"]\n",
            expected_problem: Some("within node:select: other argument types need column types"),
        },
        WithinTypesLoadTestCase {
            description: "column types without forms still need forms",
            within: "column_types = [\"cast:DATE\"]\nforms = []\n",
            expected_problem: Some("within cast:DATE: needs constructs and forms"),
        },
    ];
    for test_case in test_cases {
        let links = format!("{LINKS}[[within]]\n{}", test_case.within);

        let problems = measure_greatest(Vec::new(), &links)
            .err()
            .unwrap_or_default();

        assert_eq!(
            problems.iter().map(String::as_str).collect::<Vec<&str>>(),
            test_case
                .expected_problem
                .into_iter()
                .collect::<Vec<&str>>(),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_columns_of_two_types_within_entries_name_when_measuring_then_the_statement_is_a_problem() {
    let test_cases = [
        MixedTypesTestCase {
            description: "a DATE and a NUMBER column send GREATEST to two forms",
            column_types: &["cast:DATE", "cast:NUMBER"],
            expected_problem: Some(
                "f.toml#c: GREATEST reads columns of the types cast:DATE, cast:NUMBER, which [[within]] entries give forms of it; give the case columns of one of them",
            ),
        },
        MixedTypesTestCase {
            description: "a DATE and a TIMESTAMP column are two types, though one entry names both",
            column_types: &["cast:DATE", "cast:TIMESTAMP"],
            expected_problem: Some(
                "f.toml#c: GREATEST reads columns of the types cast:DATE, cast:TIMESTAMP, which [[within]] entries give forms of it; give the case columns of one of them",
            ),
        },
        MixedTypesTestCase {
            description: "a column of a type no entry names leaves the NUMBER column's form alone",
            column_types: &["cast:NUMBER", "cast:BOOLEAN"],
            expected_problem: None,
        },
    ];
    for test_case in test_cases {
        let statements = vec![RecordedStatement {
            calls: greatest_call(&test_case.column_types[..1]),
            column_types: test_case
                .column_types
                .iter()
                .map(|key| vec![(*key).to_owned()])
                .collect(),
            ..statement(
                "f.toml#c",
                StatementOutcome::Matching,
                &["fn:GREATEST", "node:select"],
            )
        }];
        let links = format!("{LINKS}{DATE_WITHIN}{NUMBER_WITHIN}");

        let problems = measure_greatest(statements, &links)
            .err()
            .unwrap_or_default();

        assert_eq!(
            problems.iter().map(String::as_str).collect::<Vec<&str>>(),
            test_case
                .expected_problem
                .into_iter()
                .collect::<Vec<&str>>(),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_narrowed_statement_when_measuring_then_its_calls_must_take_its_columns_type() {
    let test_cases = [
        CallTypesTestCase {
            withins: &[DATE_WITHIN, NUMBER_WITHIN],
            description: "a call over the DATE column's type narrows with no problem",
            column_type: "cast:DATE",
            calls: &[&["DATE", "DATE"]],
            expected_problem: None,
        },
        CallTypesTestCase {
            withins: &[DATE_WITHIN, NUMBER_WITHIN],
            description: "a NULL argument takes its type from the DATE one",
            column_type: "cast:DATE",
            calls: &[&["DATE", "NULL"]],
            expected_problem: None,
        },
        CallTypesTestCase {
            withins: &[DATE_WITHIN, NUMBER_WITHIN],
            description: "a statement narrowed by its DATE column but recording no call of the name fails closed",
            column_type: "cast:DATE",
            calls: &[],
            expected_problem: Some(
                "f.toml#c: GREATEST is narrowed by its cast:DATE column, but the statement records no call of it to show the call reads that type",
            ),
        },
        CallTypesTestCase {
            withins: &[DATE_WITHIN, NUMBER_WITHIN],
            description: "a call taking a NUMBER over a DATE column is a problem",
            column_type: "cast:DATE",
            calls: &[&["DATE", "NUMBER"]],
            expected_problem: Some(
                "f.toml#c: GREATEST is narrowed by its cast:DATE column, but a call of it takes an argument of the type NUMBER",
            ),
        },
        CallTypesTestCase {
            withins: &[DATE_WITHIN, NUMBER_WITHIN],
            description: "a statement whose column narrows nothing needs no call",
            column_type: "cast:BOOLEAN",
            calls: &[],
            expected_problem: None,
        },
        CallTypesTestCase {
            withins: &[INTERVAL_DATE_WITHIN, NUMBER_WITHIN],
            description: "an argument of a type the DATE entry lists as another argument type leaves the narrowing standing",
            column_type: "cast:DATE",
            calls: &[&["INTERVAL", "DATE"]],
            expected_problem: None,
        },
        CallTypesTestCase {
            withins: &[INTERVAL_DATE_WITHIN, NUMBER_WITHIN],
            description: "an argument of a type the DATE entry does not list is still a problem",
            column_type: "cast:DATE",
            calls: &[&["INTERVAL", "DATE", "NUMBER"]],
            expected_problem: Some(
                "f.toml#c: GREATEST is narrowed by its cast:DATE column, but a call of it takes an argument of the type NUMBER",
            ),
        },
        CallTypesTestCase {
            withins: &[DATE_WITHIN, INTERVAL_NUMBER_WITHIN],
            description: "another argument type listed only by the NUMBER entry excuses no DATE-narrowed call",
            column_type: "cast:DATE",
            calls: &[&["INTERVAL", "DATE"]],
            expected_problem: Some(
                "f.toml#c: GREATEST is narrowed by its cast:DATE column, but a call of it takes an argument of the type INTERVAL",
            ),
        },
    ];
    for test_case in test_cases {
        let statements = vec![RecordedStatement {
            calls: test_case
                .calls
                .iter()
                .map(|arguments| RecordedCall {
                    name: "GREATEST".to_owned(),
                    arguments: arguments
                        .iter()
                        .map(|family| (*family).to_owned())
                        .collect(),
                    parsed: false,
                })
                .collect(),
            column_types: vec![vec![test_case.column_type.to_owned()]],
            ..statement(
                "f.toml#c",
                StatementOutcome::Matching,
                &["fn:GREATEST", "node:select"],
            )
        }];
        let links = format!("{LINKS}{}", test_case.withins.concat());

        let problems = measure_greatest(statements, &links)
            .err()
            .unwrap_or_default();

        assert_eq!(
            problems.iter().map(String::as_str).collect::<Vec<&str>>(),
            test_case
                .expected_problem
                .into_iter()
                .collect::<Vec<&str>>(),
            "{}",
            test_case.description
        );
    }
}
