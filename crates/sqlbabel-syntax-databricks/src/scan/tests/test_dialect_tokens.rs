//! Databricks' tokens as the shared token types: keywords as Spark reads them, character spans.

use sqlbabel_syntax::tokens::errors::Error;
use sqlbabel_syntax::tokens::models::TokenType as T;

use crate::scan::main::dialect_tokens::dialect_tokens;
use crate::scan::tests::test_types::DialectTokensTestCase;

#[test]
fn given_sql_when_reading_dialect_tokens_then_types_texts_and_character_spans_are_sparks() {
    let test_cases = [
        DialectTokensTestCase {
            description: "TRY_CAST and QUALIFY are keywords, and ::, <=> and <> are operators",
            sql: "SELECT TRY_CAST(a AS INT), b::DATE, c <=> d FROM t QUALIFY e <> 1",
            expected_tokens: vec![
                (T::Select, "SELECT", 0, 6),
                (T::TryCast, "TRY_CAST", 7, 15),
                (T::LParen, "(", 15, 16),
                (T::Var, "a", 16, 17),
                (T::As, "AS", 18, 20),
                (T::Var, "INT", 21, 24),
                (T::RParen, ")", 24, 25),
                (T::Comma, ",", 25, 26),
                (T::Var, "b", 27, 28),
                (T::DColon, "::", 28, 30),
                (T::Date, "DATE", 30, 34),
                (T::Comma, ",", 34, 35),
                (T::Var, "c", 36, 37),
                (T::NullsafeEq, "<=>", 38, 41),
                (T::Var, "d", 42, 43),
                (T::From, "FROM", 44, 48),
                (T::Var, "t", 49, 50),
                (T::Qualify, "QUALIFY", 51, 58),
                (T::Var, "e", 59, 60),
                (T::Neq, "<>", 61, 63),
                (T::Number, "1", 64, 65),
            ],
        },
        DialectTokensTestCase {
            description: "a hint is one token holding its body, and spans count characters",
            sql: "SELECT /*+ BROADCAST(t) */ `é`.a FROM t",
            expected_tokens: vec![
                (T::Select, "SELECT", 0, 6),
                (T::Hint, "BROADCAST(t)", 7, 26),
                (T::QuotedIdentifier, "é", 27, 30),
                (T::Dot, ".", 30, 31),
                (T::Var, "a", 31, 32),
                (T::From, "FROM", 33, 37),
                (T::Var, "t", 38, 39),
            ],
        },
    ];
    for test_case in test_cases {
        let tokens = dialect_tokens(test_case.sql)
            .unwrap_or_else(|error| panic!("{}: {error}", test_case.description));
        let actual: Vec<(T, &str, usize, usize)> = tokens
            .iter()
            .map(|token| {
                (
                    token.token_type,
                    token.text.as_str(),
                    token.span.start,
                    token.span.end,
                )
            })
            .collect();
        assert_eq!(
            actual, test_case.expected_tokens,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_lexical_fault_or_an_open_hint_when_reading_dialect_tokens_then_it_is_a_tokenize_error() {
    for sql in ["SELECT 'unterminated", "SELECT /*+ BROADCAST(t) a FROM t"] {
        let result = dialect_tokens(sql);
        assert!(
            matches!(result, Err(Error::Tokenize { .. })),
            "{sql}: {result:?}"
        );
    }
}
