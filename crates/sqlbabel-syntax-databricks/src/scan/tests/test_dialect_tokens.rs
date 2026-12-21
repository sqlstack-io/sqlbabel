//! Databricks' tokens as the shared token types: keywords as Spark reads them, character spans.

use sqlbabel_syntax::tokens::models::TokenType as T;

use crate::scan::main::dialect_tokens::dialect_tokens;
use crate::scan::tests::test_types::DialectTokensTestCase;

#[test]
fn given_sql_when_reading_dialect_tokens_then_types_texts_and_character_spans_are_sparks() {
    let test_cases = [
        DialectTokensTestCase {
            description: "TRY_CAST and QUALIFY are keywords, and ::, <=> and <> are operators",
            sql: "SELECT TRY_CAST(a AS INT), b::DATE, c <=> d FROM t QUALIFY e <> 1",
            expected_tokens: Some(vec![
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
            ]),
        },
        DialectTokensTestCase {
            description: "a hint is one token holding its body, and spans count characters",
            sql: "SELECT /*+ BROADCAST(t) */ `é`.a FROM t",
            expected_tokens: Some(vec![
                (T::Select, "SELECT", 0, 6),
                (T::Hint, "BROADCAST(t)", 7, 26),
                (T::QuotedIdentifier, "é", 27, 30),
                (T::Dot, ".", 30, 31),
                (T::Var, "a", 31, 32),
                (T::From, "FROM", 33, 37),
                (T::Var, "t", 38, 39),
            ]),
        },
        DialectTokensTestCase {
            description: "a lexical fault is a tokenize error",
            sql: "SELECT 'unterminated",
            expected_tokens: None,
        },
        DialectTokensTestCase {
            description: "an open hint is a tokenize error",
            sql: "SELECT /*+ BROADCAST(t) a FROM t",
            expected_tokens: None,
        },
    ];
    for test_case in test_cases {
        let result = dialect_tokens(test_case.sql);
        let actual: Option<Vec<(T, &str, usize, usize)>> = result.as_ref().ok().map(|tokens| {
            tokens
                .iter()
                .map(|token| {
                    (
                        token.token_type,
                        token.text.as_str(),
                        token.span.start,
                        token.span.end,
                    )
                })
                .collect()
        });
        assert_eq!(
            actual, test_case.expected_tokens,
            "{}",
            test_case.description
        );
    }
}
