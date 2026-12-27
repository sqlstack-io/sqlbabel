use crate::helpers::{converted_run_error, function_from_stdin, run_function_macro};
use crate::test_types::{
    FunctionMacroOutcome, FunctionMacroTestCase, FunctionStdinOutcome, FunctionStdinTestCase,
    RunErrorTestCase,
};

#[test]
fn given_invalid_text_in_a_logical_expression_when_running_then_duckdb_raises() {
    let test_cases = [RunErrorTestCase {
        description: "AND accepts text but rejects an invalid boolean at execution",
        sql: "SELECT quantity > 1 AND 'x' AS result FROM (SELECT 2 AS quantity)",
        expected_mention: "Expected true or false in a logical expression",
    }];
    for test_case in test_cases {
        let error = converted_run_error(test_case.sql);
        assert!(
            error
                .as_deref()
                .is_some_and(|message| message.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_project_declared_sql_function_when_converting_then_its_macro_runs_in_duckdb() {
    let test_cases = [
        FunctionMacroTestCase {
            description: "a scalar body of the declared type becomes a macro computing it",
            returns: "NUMBER(10,2)",
            body: "CAST(price * 2 AS NUMBER(10,2))",
            call: "SELECT CAST(\"DOUBLED\"(1.25) AS VARCHAR)",
            flags: &[],
            expected_outcome: FunctionMacroOutcome {
                exit_code: Some(0),
                values: vec!["2.50".to_owned()],
            },
        },
        FunctionMacroTestCase {
            description: "a sqlbuild reference in the body reads the census placeholder relation",
            returns: "NUMBER(10,2)",
            body: "CAST(price + (SELECT MIN(amount) FROM __ref(\"fees\")) AS NUMBER(10,2))",
            call: "SELECT CAST(\"DOUBLED\"(1.25) AS VARCHAR)",
            flags: &[],
            expected_outcome: FunctionMacroOutcome {
                exit_code: Some(0),
                values: vec!["2.25".to_owned()],
            },
        },
        FunctionMacroTestCase {
            description: "a body reading a VARIANT carries the helper macros it calls",
            returns: "VARCHAR",
            body: "PARSE_JSON('{\"kind\":\"bug\"}'):kind::VARCHAR",
            call: "SELECT \"DOUBLED\"(1.25)",
            flags: &[],
            expected_outcome: FunctionMacroOutcome {
                exit_code: Some(0),
                values: vec!["bug".to_owned()],
            },
        },
        FunctionMacroTestCase {
            description: "a table body's columns take the declared names by position",
            returns: "TABLE (k NUMBER(10,2), j NUMBER(10,2))",
            body: "SELECT price AS j, CAST(price * 2 AS NUMBER(10,2)) AS k",
            call: "SELECT CAST(k AS VARCHAR) || ',' || CAST(j AS VARCHAR) FROM \"DOUBLED\"(1.25)",
            flags: &[],
            expected_outcome: FunctionMacroOutcome {
                exit_code: Some(0),
                values: vec!["1.25,2.50".to_owned()],
            },
        },
        FunctionMacroTestCase {
            description: "a table body naming its column otherwise is read by the declared name",
            returns: "TABLE (k NUMBER(10,2))",
            body: "SELECT price AS other_name",
            call: "SELECT CAST(k AS VARCHAR) FROM \"DOUBLED\"(1.25)",
            flags: &[],
            expected_outcome: FunctionMacroOutcome {
                exit_code: Some(0),
                values: vec!["1.25".to_owned()],
            },
        },
        FunctionMacroTestCase {
            description: "a NUMBER body of another precision than declared is refused",
            returns: "NUMBER(10,2)",
            body: "price * 2",
            call: "",
            flags: &[],
            expected_outcome: FunctionMacroOutcome {
                exit_code: Some(1),
                values: vec![],
            },
        },
        FunctionMacroTestCase {
            description: "a DATE operand in a logical condition is refused",
            returns: "BOOLEAN",
            body: "price > 1 AND DATE '2025-01-01'",
            call: "",
            flags: &[],
            expected_outcome: FunctionMacroOutcome {
                exit_code: Some(1),
                values: vec![],
            },
        },
        FunctionMacroTestCase {
            description: "a quoted lower-case parameter name resolves when quoted names ignore case",
            returns: "NUMBER(10,2)",
            body: "CAST(\"price\" * 2 AS NUMBER(10,2))",
            call: "SELECT CAST(\"DOUBLED\"(1.25) AS VARCHAR)",
            flags: &["--session", "QUOTED_IDENTIFIERS_IGNORE_CASE=true"],
            expected_outcome: FunctionMacroOutcome {
                exit_code: Some(0),
                values: vec!["2.50".to_owned()],
            },
        },
        FunctionMacroTestCase {
            description: "the same body is refused under the default session, where case counts",
            returns: "NUMBER(10,2)",
            body: "CAST(\"price\" * 2 AS NUMBER(10,2))",
            call: "",
            flags: &[],
            expected_outcome: FunctionMacroOutcome {
                exit_code: Some(1),
                values: vec![],
            },
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            run_function_macro(
                (test_case.returns, test_case.body),
                test_case.call,
                test_case.flags
            ),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_body_on_standard_input_when_converting_then_refusals_print_as_json_and_diagnostics() {
    let test_cases = [
        FunctionStdinTestCase {
            description: "a refused body prints a JSON refusal report and an underlined diagnostic",
            name: "DOUBLED",
            body: "price > 1 AND\n  DATE '2025-01-01'",
            expected_outcome: FunctionStdinOutcome {
                exit_code: Some(1),
                converted: Some(false),
                first_code: Some("SBL0003".to_owned()),
                stderr_lines: vec![
                    "error[SBL0003]: SQLBabel can't convert AND for these types"
                        .to_owned(),
                    " --> <stdin>:1:1".to_owned(),
                ],
            },
        },
        FunctionStdinTestCase {
            description: "a function the project does not declare is a usage error, exit 2",
            name: "TRIPLED",
            body: "price * 3",
            expected_outcome: FunctionStdinOutcome {
                exit_code: Some(2),
                converted: None,
                first_code: None,
                stderr_lines: vec![
                    "sqlbabel function: failed: no function TRIPLED is declared; declare it in the project's functions folder".to_owned(),
                ],
            },
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            function_from_stdin(test_case.name, test_case.body),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}
