//! SQLite effect statements converted to DuckDB, and the ones refused.

use crate::sqlite::analysis::main::analyze_effect::analyze_effect;
use crate::sqlite::conversion::tests::test_types::EffectTestCase;

#[test]
fn given_sqlite_effect_statements_when_converted_then_duckdb_runs_them_alike_or_they_are_refused() {
    let test_cases = [
        EffectTestCase {
            description: "BEGIN in any locking mode, END and ROLLBACK keep one connection's transaction",
            setup: &[],
            statements: &["BEGIN IMMEDIATE TRANSACTION", "END TRANSACTION", "BEGIN", "ROLLBACK"],
            expected_statements: &["BEGIN TRANSACTION", "COMMIT", "BEGIN TRANSACTION", "ROLLBACK"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "rolling back to a savepoint, which DuckDB lacks, is refused",
            setup: &[],
            statements: &["BEGIN", "ROLLBACK TO SAVEPOINT s"],
            expected_statements: &[],
            expected_refusal: "no savepoints",
        },
        EffectTestCase {
            description: "turning on foreign-key enforcement, which conversion assumes off, is refused loudly",
            setup: &[],
            statements: &["PRAGMA foreign_keys = ON"],
            expected_statements: &[],
            expected_refusal: "PRAGMA foreign_keys = ON",
        },
        EffectTestCase {
            description: "a pragma in the setup refuses the case too",
            setup: &["PRAGMA foreign_keys = 1"],
            statements: &["BEGIN"],
            expected_statements: &[],
            expected_refusal: "PRAGMA foreign_keys = ON",
        },
    ];
    for test_case in test_cases {
        let setup: Vec<String> = test_case.setup.iter().map(|sql| (*sql).to_owned()).collect();
        let statements: Vec<String> = test_case
            .statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let converted = analyze_effect((&setup, &statements), &[]);
        let converted_statements: Vec<String> = converted
            .as_ref()
            .map_or_else(|_| Vec::new(), |converted| converted.statements.clone());
        let reason: String = converted
            .as_ref()
            .map_or_else(|refusal| refusal.reason.clone(), |_| String::new());
        let expected_statements: Vec<String> = test_case
            .expected_statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        assert_eq!(
            (
                converted_statements,
                reason.contains(test_case.expected_refusal),
                reason.is_empty()
            ),
            (
                expected_statements,
                true,
                test_case.expected_refusal.is_empty()
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}
