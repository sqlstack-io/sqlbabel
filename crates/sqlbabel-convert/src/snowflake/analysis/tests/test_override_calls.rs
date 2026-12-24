use crate::snowflake::conversion::models::{ConversionOptions, Converted, UserOverride};
use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_parse::parsing::main::parse_source::parse_source;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_syntax::Dialect;

use crate::snowflake::analysis::_helpers::override_calls::overrides_applied;
use crate::snowflake::analysis::tests::test_types::OverrideCallsTestCase;

#[test]
fn given_an_override_when_converted_sql_skips_a_call_then_the_statement_is_refused() {
    let test_cases = [
        OverrideCallsTestCase {
            description: "each call reaches the override's macro",
            sql: "SELECT UPPER(s) AS a, UPPER(s) AS b FROM t",
            emitted: "SELECT \"__sqlbabel_override__SHOUT\"(s), \"__sqlbabel_override__SHOUT\"(s)",
            expected_refused: false,
        },
        OverrideCallsTestCase {
            description: "one call converted past the override by a built-in rule",
            sql: "SELECT UPPER(s) AS a, UPPER(s) AS b FROM t",
            emitted: "SELECT \"__sqlbabel_override__SHOUT\"(s), upper(s)",
            expected_refused: true,
        },
        OverrideCallsTestCase {
            description: "a literal spelling the name is not a call",
            sql: "SELECT 'UPPER(s)' AS a FROM t",
            emitted: "SELECT 'UPPER(s)'",
            expected_refused: false,
        },
    ];
    let replacement = UserOverride {
        name: "SHOUT".to_owned(),
        arguments: Vec::new(),
        returns: SnowflakeType::Varchar,
        body: "upper(x)".to_owned(),
        sha256: String::new(),
    };
    let mut options = ConversionOptions::default();
    options.overrides.insert("UPPER".to_owned(), replacement);
    for test_case in test_cases {
        let statements =
            parse_source(test_case.sql, Dialect::Snowflake).expect("the statement parses");
        let converted = Converted {
            sql: test_case.emitted.to_owned(),
            python_table_functions: Vec::new(),
            columns: Vec::new(),
            provenance: Provenance::default(),
            raises: Default::default(),
            divergence_uses: Vec::new(),
            step_sites: Vec::new(),
            steps: Vec::new(),
        };
        let outcome = overrides_applied(converted, &statements[0], &options);
        assert_eq!(
            outcome
                .err()
                .is_some_and(|refusal| refusal.reason.contains("does not reach here")),
            test_case.expected_refused,
            "{}",
            test_case.description
        );
    }
}
