//! Transact-SQL's tokens as the shared token types: keywords as SQL Server reads them, character spans.

use sqlbabel_syntax::tokens::errors::Error;
use sqlbabel_syntax::tokens::models::TokenType as T;

use crate::scan::main::dialect_tokens::dialect_tokens;
use crate::scan::tests::test_types::DialectTokensTestCase;

#[test]
fn given_sql_when_reading_dialect_tokens_then_types_texts_and_character_spans_are_sql_servers() {
    let test_cases = [
        DialectTokensTestCase {
            description: "TRY_CAST and datetime are keywords, while QUALIFY and @variables are names",
            sql: "SELECT TRY_CAST(@v AS datetime), qualify FROM t WHERE a <> N'é' AND b >= 2",
            expected_tokens: vec![
                (T::Select, "SELECT", 0, 6),
                (T::TryCast, "TRY_CAST", 7, 15),
                (T::LParen, "(", 15, 16),
                (T::Var, "@v", 16, 18),
                (T::As, "AS", 19, 21),
                (T::DateTime, "datetime", 22, 30),
                (T::RParen, ")", 30, 31),
                (T::Comma, ",", 31, 32),
                (T::Var, "qualify", 33, 40),
                (T::From, "FROM", 41, 45),
                (T::Var, "t", 46, 47),
                (T::Where, "WHERE", 48, 53),
                (T::Var, "a", 54, 55),
                (T::Neq, "<>", 56, 58),
                (T::String, "é", 59, 63),
                (T::And, "AND", 64, 67),
                (T::Var, "b", 68, 69),
                (T::Gte, ">=", 70, 72),
                (T::Number, "2", 73, 74),
            ],
        },
        DialectTokensTestCase {
            description: "bracketed and double-quoted names are undoubled",
            sql: "SELECT [a]]b], \"c\"\"d\"",
            expected_tokens: vec![
                (T::Select, "SELECT", 0, 6),
                (T::QuotedIdentifier, "a]b", 7, 13),
                (T::Comma, ",", 13, 14),
                (T::QuotedIdentifier, "c\"d", 15, 21),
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
fn given_a_lexical_fault_when_reading_dialect_tokens_then_it_is_a_tokenize_error() {
    let result = dialect_tokens("SELECT 'unterminated");
    assert!(matches!(result, Err(Error::Tokenize { .. })), "{result:?}");
}
