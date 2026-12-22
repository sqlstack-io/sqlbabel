//! ClickHouse's tokens as the shared token types: keywords as its parser reads them, character spans.

use sqlbabel_syntax::tokens::models::TokenType as T;

use crate::scan::main::dialect_tokens::dialect_tokens;
use crate::scan::tests::test_types::DialectTokensTestCase;

#[test]
fn given_sql_when_reading_dialect_tokens_then_types_texts_and_character_spans_are_clickhouses() {
    let test_cases = [
        DialectTokensTestCase {
            description: "CAST, Date and QUALIFY are keywords, Int32 is a name, and ::, <=, != and <=> are operators",
            sql: "SELECT CAST(a AS Date), b::Int32, c <= 1 FROM t WHERE d != 'x' QUALIFY e <=> f",
            expected_tokens: Some(vec![
                (T::Select, "SELECT", 0, 6),
                (T::Cast, "CAST", 7, 11),
                (T::LParen, "(", 11, 12),
                (T::Var, "a", 12, 13),
                (T::As, "AS", 14, 16),
                (T::Date, "Date", 17, 21),
                (T::RParen, ")", 21, 22),
                (T::Comma, ",", 22, 23),
                (T::Var, "b", 24, 25),
                (T::DColon, "::", 25, 27),
                (T::Var, "Int32", 27, 32),
                (T::Comma, ",", 32, 33),
                (T::Var, "c", 34, 35),
                (T::Lte, "<=", 36, 38),
                (T::Number, "1", 39, 40),
                (T::From, "FROM", 41, 45),
                (T::Var, "t", 46, 47),
                (T::Where, "WHERE", 48, 53),
                (T::Var, "d", 54, 55),
                (T::Neq, "!=", 56, 58),
                (T::String, "x", 59, 62),
                (T::Qualify, "QUALIFY", 63, 70),
                (T::Var, "e", 71, 72),
                (T::NullsafeEq, "<=>", 73, 76),
                (T::Var, "f", 77, 78),
            ]),
        },
        DialectTokensTestCase {
            description: "curly quotes and heredocs are decoded, and spans count characters",
            sql: "SELECT \u{2018}é\u{2019}, \u{201C}naïve\u{201D}, $t$ü$t$",
            expected_tokens: Some(vec![
                (T::Select, "SELECT", 0, 6),
                (T::String, "é", 7, 10),
                (T::Comma, ",", 10, 11),
                (T::QuotedIdentifier, "naïve", 12, 19),
                (T::Comma, ",", 19, 20),
                (T::String, "ü", 21, 28),
            ]),
        },
        DialectTokensTestCase {
            description: "a lexical fault is a tokenize error",
            sql: "SELECT 'unterminated",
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
