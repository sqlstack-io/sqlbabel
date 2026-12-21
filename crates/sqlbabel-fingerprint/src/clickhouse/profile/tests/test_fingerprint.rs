use crate::clickhouse::profile::tests::test_types::{
    DialectNameTestCase, FailureTestCase, StabilityTestCase,
};
use crate::fingerprint::errors::FingerprintError;
use crate::fingerprint::main::query_fingerprint::query_fingerprint;
use crate::fingerprint::models::FingerprintDialect;

#[test]
fn given_two_queries_when_fingerprinted_then_only_meaningful_edits_change_the_digest() {
    let test_cases = [
        StabilityTestCase {
            description: "a ClickHouse # comment is a comment, so adding one changes nothing",
            dialect: FingerprintDialect::ClickHouse,
            first: "SELECT a FROM t # why\nWHERE b = 1",
            second: "SELECT a FROM t WHERE b = 1",
            expected_same: true,
        },
        StabilityTestCase {
            description: "ClickHouse keyword case is ignored",
            dialect: FingerprintDialect::ClickHouse,
            first: "SELECT a FROM t WHERE b IN (1, 2) AND NOT c = 1",
            second: "select a from t where b in (1, 2) and not c = 1",
            expected_same: true,
        },
        StabilityTestCase {
            description: "ClickHouse compares names by case, so a keyword-like name keeps its case",
            dialect: FingerprintDialect::ClickHouse,
            first: "SELECT Date FROM t",
            second: "SELECT date FROM t",
            expected_same: false,
        },
        StabilityTestCase {
            description: "a selected column named like a keyword keeps its case, so the outer query picks a different column",
            dialect: FingerprintDialect::ClickHouse,
            first: "SELECT To FROM (SELECT 1 AS To, 2 AS to)",
            second: "SELECT to FROM (SELECT 1 AS To, 2 AS to)",
            expected_same: false,
        },
        StabilityTestCase {
            description: "ClickHouse compares function names by case, so a call keeps its case",
            dialect: FingerprintDialect::ClickHouse,
            first: "SELECT toString(1)",
            second: "SELECT tostring(1)",
            expected_same: false,
        },
        StabilityTestCase {
            description: "a keyword before a parenthesis still folds where the parser reads it as one",
            dialect: FingerprintDialect::ClickHouse,
            first: "SELECT a FROM t WHERE b NOT IN (1) AND exists(SELECT 1)",
            second: "select a from t where b not in (1) and EXISTS(select 1)",
            expected_same: true,
        },
        StabilityTestCase {
            description: "a heredoc's body is significant",
            dialect: FingerprintDialect::ClickHouse,
            first: "SELECT $t$a$t$",
            second: "SELECT $t$b$t$",
            expected_same: false,
        },
    ];
    for test_case in test_cases {
        let first = query_fingerprint(test_case.first, test_case.dialect);
        let second = query_fingerprint(test_case.second, test_case.dialect);
        assert!(
            first.is_ok() && second.is_ok(),
            "{}: {first:?} {second:?}",
            test_case.description
        );
        assert_eq!(
            first == second,
            test_case.expected_same,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_untokenizable_sql_when_fingerprinted_then_the_lexer_message_is_reported() {
    let test_cases = [FailureTestCase {
        description: "an unclosed string under ClickHouse's lexer",
        dialect: FingerprintDialect::ClickHouse,
        sql: "SELECT 'open FROM orders",
        expected_fragment: "Single quoted string is not closed",
    }];
    for test_case in test_cases {
        let message: String = query_fingerprint(test_case.sql, test_case.dialect)
            .err()
            .map(|error: FingerprintError| error.to_string())
            .unwrap_or_default();
        assert!(
            message.contains(test_case.expected_fragment),
            "{}: {message}",
            test_case.description
        );
    }
}

#[test]
fn given_dialect_names_when_resolved_then_each_spelling_names_its_dialect() {
    let test_cases = [DialectNameTestCase {
        description: "ClickHouse by its own name",
        name: "clickhouse",
        expected_dialect: Ok(FingerprintDialect::ClickHouse),
    }];
    for test_case in test_cases {
        assert_eq!(
            FingerprintDialect::from_name(test_case.name),
            test_case.expected_dialect,
            "{}",
            test_case.description
        );
    }
}
