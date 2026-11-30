use crate::sqlite::journal::tests::helpers::{binding_problems, bound_case, bound_import};
use crate::sqlite::journal::tests::test_types::{
    BindingLoadTestCase, BoundImport, BoundImportTestCase,
};

#[test]
fn given_two_cases_running_one_query_with_other_values_when_a_journal_answers_one_then_only_that_case_is_recorded()
 {
    let test_cases = [BoundImportTestCase {
        description: "a line bound to 1 does not answer the case bound to '1', though both send the same SQL",
        query: "SELECT ?1 AS r FROM input",
        bindings: (
            "[{ marker = \"?1\", value = \"1\" }]",
            "[{ marker = \"?1\", value = \"'1'\" }]",
        ),
        expected_import: BoundImport {
            same_sql: true,
            same_hash: false,
            imported_rows: 1,
            answered_recorded: true,
            other_recorded: false,
        },
    }];

    for test_case in test_cases {
        assert_eq!(
            bound_import(test_case.query, test_case.bindings),
            test_case.expected_import,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_bindings_the_recorder_cannot_bind_when_cases_load_then_loading_fails_naming_the_case() {
    let test_cases = [
        BindingLoadTestCase {
            description: "a marker numbered 0",
            case: bound_case("t001", "SELECT ?1 AS r FROM input", "[{ marker = \"?0\", value = \"1\" }]"),
            expected_problem: "`?0` is no",
        },
        BindingLoadTestCase {
            description: "a value that is no literal",
            case: bound_case("t001", "SELECT ?1 AS r FROM input", "[{ marker = \"?1\", value = \"abs(1)\" }]"),
            expected_problem: "is no single literal",
        },
        BindingLoadTestCase {
            description: "one marker bound twice",
            case: bound_case(
                "t001",
                "SELECT ?1 AS r FROM input",
                "[{ marker = \"?1\", value = \"1\" }, { marker = \"?1\", value = \"2\" }]",
            ),
            expected_problem: "is bound twice",
        },
        BindingLoadTestCase {
            description: "bindings on an expression case",
            case: "\n[[case]]\nid = \"t001\"\ndescription = \"d\"\ncolumns = [{ name = \"x1\", type = \"integer\" }]\n\
                   rows = [[\"1\"]]\nexpression = \"?1\"\nbinding = [{ marker = \"?1\", value = \"1\" }]\ntags = [\"type-combination\"]\n"
                .to_owned(),
            expected_problem: "only a query case",
        },
    ];

    for test_case in test_cases {
        let problems = binding_problems(&test_case.case);

        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("form.toml#t001")
                    && problem.contains(test_case.expected_problem)),
            "{}: {problems:?}",
            test_case.description
        );
    }
}
