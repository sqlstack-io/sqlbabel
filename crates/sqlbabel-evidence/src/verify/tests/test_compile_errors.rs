use std::path::Path;

use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::verify::tests::helpers::{
    compile_error_judgement_for, parameter_rejection_for, unclassed_rejection_for,
};
use crate::verify::tests::test_types::{
    CompileErrorTestCase, ParameterRejectionTestCase, UnclassedRejectionTestCase,
};

#[test]
fn given_parameter_errors_when_verifying_then_only_declared_snowflake_compile_failures_match() {
    let policies = Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy");
    let source = load_policy(&policies.join("policy.toml")).expect("Snowflake policy");
    let control = load_policy(&policies.join("policy-databricks.toml")).expect("Databricks policy");
    let boolean =
        "SQL compilation error:\ninvalid type [TO_BOOLEAN(INPUT.X)] for parameter 'TO_BOOLEAN'";
    let test_cases = [
        ParameterRejectionTestCase {
            description: "BOOLAND_AGG rejects a FLOAT",
            errno: 1007,
            message: boolean,
            expected_rejected: true,
        },
        ParameterRejectionTestCase {
            description: "BOOLOR_AGG rejects a FLOAT",
            errno: 1007,
            message: boolean,
            expected_rejected: true,
        },
        ParameterRejectionTestCase {
            description: "BOOLXOR_AGG rejects a FLOAT",
            errno: 1007,
            message: boolean,
            expected_rejected: true,
        },
        ParameterRejectionTestCase {
            description: "explicit BOOLEAN cast",
            errno: 1007,
            message: "SQL compilation error:\ninvalid type [CAST(INPUT.F AS BOOLEAN)] for parameter 'TO_BOOLEAN'",
            expected_rejected: true,
        },
        ParameterRejectionTestCase {
            description: "TO_BOOLEAN of a FLOAT",
            errno: 1007,
            message: "SQL compilation error:\ninvalid type [TO_BOOLEAN(INPUT.F)] for parameter 'TO_BOOLEAN'",
            expected_rejected: true,
        },
        ParameterRejectionTestCase {
            description: "negative row count",
            errno: 1046,
            message: "SQL compilation error:\nInvalid value [-1] for function 'GENERATOR', parameter ROWCOUNT:  must be non-negative.",
            expected_rejected: true,
        },
        ParameterRejectionTestCase {
            description: "runtime NULL sequence sign",
            errno: 100050,
            message: "Invalid parameter value: NULL. Reason: sign must not be NULL",
            expected_rejected: false,
        },
        ParameterRejectionTestCase {
            description: "missing compilation prefix",
            errno: 1007,
            message: "invalid type [TO_BOOLEAN(INPUT.X)] for parameter 'TO_BOOLEAN'",
            expected_rejected: false,
        },
        ParameterRejectionTestCase {
            description: "wrong error number despite matching message",
            errno: 1046,
            message: boolean,
            expected_rejected: false,
        },
        ParameterRejectionTestCase {
            description: "unrelated parameter type",
            errno: 1007,
            message: "SQL compilation error:\ninvalid type [INPUT.X] for parameter 'TO_DATE'",
            expected_rejected: false,
        },
        ParameterRejectionTestCase {
            description: "a different generator parameter",
            errno: 1046,
            message: "SQL compilation error:\nInvalid value [-1] for function 'GENERATOR', parameter TIMELIMIT: must be non-negative.",
            expected_rejected: false,
        },
        ParameterRejectionTestCase {
            description: "NTH_VALUE uses the same error number",
            errno: 1046,
            message: "SQL compilation error:\nInvalid value [1001] for function 'NTH_VALUE', parameter 2: N cannot be larger than 1000",
            expected_rejected: false,
        },
        ParameterRejectionTestCase {
            description: "invalid format string",
            errno: 1046,
            message: "SQL compilation error:\nInvalid value [{:L}] for function 'FORMAT_STRING_TEMPLATE', parameter 1: invalid format string",
            expected_rejected: false,
        },
    ];
    for test_case in test_cases {
        let rejected = |dialect, declared, state| {
            parameter_rejection_for(dialect, declared, state, test_case.errno, test_case.message)
        };
        assert_eq!(
            rejected(source.source_dialect, true, "22023"),
            test_case.expected_rejected,
            "{}",
            test_case.description
        );
        assert!(!rejected(source.source_dialect, false, "22023"));
        assert!(!rejected(source.source_dialect, true, "22018"));
        assert!(!rejected(control.source_dialect, true, "22023"));
    }
}

#[test]
fn given_a_recorded_error_when_verifying_then_compile_errors_are_declared_and_match_a_refusal() {
    let test_cases = [
        CompileErrorTestCase {
            description: "an undeclared syntax error fails",
            sqlstate: "42000",
            declared: false,
            with_setup: false,
            expected_failed: true,
            expected_rejected: false,
        },
        CompileErrorTestCase {
            description: "an undeclared unsupported-feature error fails",
            sqlstate: "0A000",
            declared: false,
            with_setup: false,
            expected_failed: true,
            expected_rejected: false,
        },
        CompileErrorTestCase {
            description: "a declared compile error passes the check",
            sqlstate: "42601",
            declared: true,
            with_setup: false,
            expected_failed: false,
            expected_rejected: true,
        },
        CompileErrorTestCase {
            description: "a case creating functions is not pre-checked, so it needs no declaration",
            sqlstate: "42P13",
            declared: false,
            with_setup: true,
            expected_failed: false,
            expected_rejected: false,
        },
        CompileErrorTestCase {
            description: "a data exception is the case's outcome, never a compile error",
            sqlstate: "22012",
            declared: false,
            with_setup: false,
            expected_failed: false,
            expected_rejected: false,
        },
        CompileErrorTestCase {
            description: "a declared case that recorded a runtime error stays a plain refusal",
            sqlstate: "22012",
            declared: true,
            with_setup: false,
            expected_failed: false,
            expected_rejected: false,
        },
        CompileErrorTestCase {
            description: "a declared unsupported-feature error matches a refusal",
            sqlstate: "0A000",
            declared: true,
            with_setup: false,
            expected_failed: false,
            expected_rejected: true,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            compile_error_judgement_for(
                test_case.sqlstate,
                test_case.declared,
                test_case.with_setup
            ),
            (test_case.expected_failed, test_case.expected_rejected),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_declared_compile_error_naming_no_sqlstate_when_verifying_then_it_matches_only_a_refusal_quoting_it()
 {
    let policies = Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy");
    let source = load_policy(&policies.join("policy-databricks.toml")).expect("Databricks policy");
    let control = load_policy(&policies.join("policy.toml")).expect("Snowflake policy");
    let message =
        "The duration and time inputs to window must be an integer, long or string literal.";
    let test_cases = [
        UnclassedRejectionTestCase {
            description: "a refusal quoting the message without its position matches",
            message: "The duration and time inputs to window must be an integer, long or string literal.; line 1 pos 124",
            reason: "outside a rule's type conditions: The duration and time inputs to window must be an integer, long or string literal.",
            expected_rejected: true,
        },
        UnclassedRejectionTestCase {
            description: "a refusal for another reason stays a refusal",
            message: "The duration and time inputs to window must be an integer, long or string literal.; line 1 pos 124",
            reason: "missing rule: no rule converts the function WINDOW",
            expected_rejected: false,
        },
        UnclassedRejectionTestCase {
            description: "a refusal quoting only part of the message stays a refusal",
            message: "The duration and time inputs to window must be an integer, long or string literal.; line 1 pos 124",
            reason: "outside a rule's type conditions: must be an integer, long or string literal.",
            expected_rejected: false,
        },
        UnclassedRejectionTestCase {
            description: "a message without the position Databricks appends to an unclassed compile error stays a refusal",
            message,
            reason: "outside a rule's type conditions: The duration and time inputs to window must be an integer, long or string literal.",
            expected_rejected: false,
        },
        UnclassedRejectionTestCase {
            description: "a malformed position does not identify a recorded rejection",
            message: "The duration and time inputs to window must be an integer, long or string literal.; line 1 pos x",
            reason: "outside a rule's type conditions: The duration and time inputs to window must be an integer, long or string literal.",
            expected_rejected: false,
        },
        UnclassedRejectionTestCase {
            description: "even a verbatim runtime message is not a compile rejection",
            message: "Invalid XPath 'Spark SQL'; line 1 pos 7",
            reason: "outside a rule's type conditions: Invalid XPath 'Spark SQL'",
            expected_rejected: false,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            unclassed_rejection_for(source.source_dialect, test_case.message, test_case.reason),
            test_case.expected_rejected,
            "{}",
            test_case.description
        );
        assert!(!unclassed_rejection_for(
            control.source_dialect,
            test_case.message,
            test_case.reason
        ));
    }
}
