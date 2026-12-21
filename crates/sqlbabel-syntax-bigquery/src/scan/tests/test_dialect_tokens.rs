//! GoogleSQL's tokens as the shared token types: keywords as GoogleSQL reads them, character spans.

use sqlbabel_syntax::tokens::errors::Error;
use sqlbabel_syntax::tokens::models::TokenType as T;

use crate::scan::main::dialect_tokens::dialect_tokens;
use crate::scan::tests::test_types::DialectTokensTestCase;

#[test]
fn given_sql_when_reading_dialect_tokens_then_types_texts_and_character_spans_are_googlesqls() {
    let test_cases = [
        DialectTokensTestCase {
            description: "SAFE_CAST and QUALIFY are GoogleSQL keywords, and INT64 is a name",
            sql: "SELECT SAFE_CAST(x AS INT64) FROM t QUALIFY y > 1",
            expected_tokens: vec![
                (T::Select, "SELECT", 0, 6),
                (T::SafeCast, "SAFE_CAST", 7, 16),
                (T::LParen, "(", 16, 17),
                (T::Var, "x", 17, 18),
                (T::As, "AS", 19, 21),
                (T::Var, "INT64", 22, 27),
                (T::RParen, ")", 27, 28),
                (T::From, "FROM", 29, 33),
                (T::Var, "t", 34, 35),
                (T::Qualify, "QUALIFY", 36, 43),
                (T::Var, "y", 44, 45),
                (T::Gt, ">", 46, 47),
                (T::Number, "1", 48, 49),
            ],
        },
        DialectTokensTestCase {
            description: "spans count characters after non-ASCII text, and quoted values are decoded",
            sql: "select 'é' = `naïve`, DATE '2024-01-01' <= d",
            expected_tokens: vec![
                (T::Select, "select", 0, 6),
                (T::String, "é", 7, 10),
                (T::Eq, "=", 11, 12),
                (T::QuotedIdentifier, "naïve", 13, 20),
                (T::Comma, ",", 20, 21),
                (T::Date, "DATE", 22, 26),
                (T::String, "2024-01-01", 27, 39),
                (T::Lte, "<=", 40, 42),
                (T::Var, "d", 43, 44),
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
