//! Reading SQL with SQL Server's own Transact-SQL scanner and parser, which give the formatter SQL Server's tokens and trees.

use std::collections::HashMap;
use std::mem::{Discriminant, discriminant};

use sqlbabel_parse::sqlserver::scan::models::{NumberKind, Token, TokenKind};
use sqlbabel_parse::sqlserver::{StrictFailure, parse_strict, scan};
use sqlbabel_syntax::tokens::models::TokenType;
use sqlbabel_syntax::{Dialect, Expression, ExpressionWalk};

use crate::dialects::main::gap_comments::gap_comments;
use crate::dialects::main::shared_type::shared_type;
use crate::dialects::models::Comment;
use crate::dialects::models::CommentSyntax;
use crate::dialects::models::Lexeme;
use crate::dialects::models::StatementSpan;
use crate::format::constants::{PARSE_FAILURE, TOKENIZE_FAILURE};
use crate::sqlserver::profile::constants::{
    BATCH_SEPARATOR, BATCH_SEPARATOR_FAILURE, OPAQUE_STATEMENT_FAILURE, PARTITION_SCHEME,
};

/// Transact-SQL's comments: `--` to the end of the line, and `/* */`, which nest.
const TRANSACT_SQL_COMMENTS: CommentSyntax = CommentSyntax {
    hash: false,
    nested: true,
};

/// Keep the existing refusal until layout can distinguish these statements' keywords from names.
fn lacks_layout(node: &Expression) -> bool {
    match node {
        Expression::UtilityStatement(statement) => matches!(
            statement.kind.as_str(),
            "READTEXT"
                | "UPDATETEXT"
                | "WRITETEXT"
                | "EXECUTE AS"
                | "REVERT"
                | "REVERT WITH COOKIE"
                | "ENABLE TRIGGER"
                | "DISABLE TRIGGER"
                | "WAITFOR DELAY"
                | "WAITFOR TIME"
                | "THROW"
                | "RAISERROR"
                | "CREATE STATISTICS"
                | "UPDATE STATISTICS"
        ),
        Expression::AlterObject(object) => object.kind == PARTITION_SCHEME,
        Expression::Set(set) => matches!(set.expressions.as_slice(), [Expression::MethodCall(_)]),
        Expression::SetStatement(set) => set
            .items
            .iter()
            .any(|item| matches!(item.kind.as_deref(), Some("IDENTITY_INSERT" | "OFFSETS"))),
        Expression::Transaction(transaction) => matches!(
            transaction.modes.as_deref(), Some(Expression::Var(mode)) if mode.this == "DISTRIBUTED"
        ),
        _ => false,
    }
}

/// Keep the original refusal, including the authored case of a qualified call's modifier.
fn layout_refusal(sql: &str, statement: &Expression) -> Option<String> {
    statement.parse_only_clause()?;
    for node in statement.dfs() {
        match node {
            Expression::Insert(write) if write.top.is_some() => break,
            Expression::Update(write) if write.top.is_some() => break,
            Expression::Delete(write) if write.top.is_some() => break,
            Expression::ModifiedCall(call) => {
                if let Some(span) = call.call.span.0
                    && let Some(word) = scan(sql)
                        .into_iter()
                        .skip_while(|token| {
                            token.span.start < span.start || token.kind != TokenKind::Char('(')
                        })
                        .nth(1)
                {
                    return Some(format!(
                        "{PARSE_FAILURE}: Incorrect syntax near '{}'.",
                        word.value
                    ));
                }
                break;
            }
            _ => {}
        }
    }
    Some(OPAQUE_STATEMENT_FAILURE.to_string())
}

/// Read statement spans, refusing opaque or parse-only statements even inside a block.
pub(crate) fn parse_sqlserver(sql: &str) -> Result<(Vec<Expression>, Vec<StatementSpan>), String> {
    let parsed = parse_strict(sql).map_err(|failure| match failure {
        StrictFailure::Parse(error) => format!("{PARSE_FAILURE}: {}", error.message),
    })?;
    if let Some(reason) = parsed
        .statements
        .iter()
        .find_map(|tree| layout_refusal(sql, tree))
    {
        return Err(reason);
    }
    if !parsed.gaps.is_empty()
        || parsed
            .statements
            .iter()
            .any(|tree| tree.contains(lacks_layout))
    {
        return Err(OPAQUE_STATEMENT_FAILURE.to_string());
    }
    let spans: Vec<StatementSpan> = parsed
        .ranges
        .iter()
        .map(|range| StatementSpan {
            start: range.start,
            end: range.end,
            depth: range.depth,
        })
        .collect();
    Ok((parsed.statements, spans))
}

/// The tokens and comments of `sql` as Transact-SQL's scanner reads them; a `GO` batch separator is refused.
pub(crate) fn lex_sqlserver(sql: &str) -> Result<(Vec<Lexeme>, Vec<Comment>), String> {
    let tokens: Vec<Token> = scan(sql);
    if let Some(fault) = tokens
        .iter()
        .find(|token| matches!(token.kind, TokenKind::Fault(_)))
    {
        return Err(format!("{TOKENIZE_FAILURE}: {}", fault.value));
    }
    let starts = tokens.iter().map(|token| token.start).chain([sql.len()]);
    let ends = std::iter::once(0).chain(tokens.iter().map(|token| token.end));
    let comments: Vec<Comment> = ends
        .zip(starts)
        .flat_map(|(start, end)| gap_comments(sql, start, end, TRANSACT_SQL_COMMENTS))
        .collect();
    if let Some(position) = uncovered(sql, &tokens, &comments) {
        return Err(format!(
            "{TOKENIZE_FAILURE}: no token covers byte {position}"
        ));
    }
    if (0..tokens.len()).any(|position| batch_separator(sql, &tokens, position)) {
        return Err(BATCH_SEPARATOR_FAILURE.to_string());
    }
    let mut kinds: HashMap<(&str, Discriminant<TokenKind>), TokenType> = HashMap::new();
    let mut lexemes: Vec<Lexeme> = Vec::with_capacity(tokens.len());
    for (index, token) in tokens.iter().enumerate() {
        let raw = &sql[token.start..token.end];
        let mut kind = *kinds
            .entry((raw, discriminant(&token.kind)))
            .or_insert_with(|| token_type(token, raw));
        if token.kind == TokenKind::Word && is_type_identifier(&tokens, index) {
            kind = TokenType::Identifier;
        }
        lexemes.push(Lexeme {
            start: token.start,
            end: token.end,
            kind,
            raw: raw.to_string(),
        });
    }
    Ok((lexemes, comments))
}

/// A qualifier or an XML collection name can have the spelling of a built-in type.
fn is_type_identifier(tokens: &[Token], index: usize) -> bool {
    match tokens.get(index + 1).map(|token| &token.kind) {
        Some(TokenKind::Char('.')) => return true,
        Some(TokenKind::Char(')')) => {}
        _ => return false,
    }
    let before = match &tokens[..index] {
        [before @ .., mode]
            if mode.kind == TokenKind::Word
                && (mode.value.eq_ignore_ascii_case("CONTENT")
                    || mode.value.eq_ignore_ascii_case("DOCUMENT")) =>
        {
            before
        }
        before => before,
    };
    matches!(before, [.., xml, open] if open.kind == TokenKind::Char('(')
        && matches!(xml.kind, TokenKind::Word | TokenKind::Quoted(_))
        && xml.value.eq_ignore_ascii_case("XML"))
}

/// The first byte the scanner skipped that is neither whitespace nor inside a comment, which a layout would drop.
fn uncovered(sql: &str, tokens: &[Token], comments: &[Comment]) -> Option<usize> {
    sql.char_indices()
        .find(|&(at, character)| {
            let token = tokens.partition_point(|token| token.end <= at);
            let comment = comments.partition_point(|comment| comment.end <= at);
            !character.is_whitespace()
                && !tokens.get(token).is_some_and(|token| token.start <= at)
                && !comments
                    .get(comment)
                    .is_some_and(|comment| comment.start <= at)
        })
        .map(|(at, _)| at)
}

/// Whether token `position` is a `GO` alone on its line or followed only by a repeat count, which a client reads as a batch separator, not SQL.
fn batch_separator(sql: &str, tokens: &[Token], position: usize) -> bool {
    let token = &tokens[position];
    if token.kind != TokenKind::Word || !token.value.eq_ignore_ascii_case(BATCH_SEPARATOR) {
        return false;
    }
    let line_start = sql[..token.start].rfind('\n').map_or(0, |at| at + 1);
    let line_end = sql[token.end..]
        .find('\n')
        .map_or(sql.len(), |at| token.end + at);
    let on_line = |offset: usize| {
        tokens
            .get(offset)
            .is_some_and(|other| other.start < line_end)
    };
    let after_previous = position == 0 || tokens[position - 1].end <= line_start;
    let count = tokens.get(position + 1).is_some_and(|next| {
        next.kind == TokenKind::Number(NumberKind::Integer) && next.start < line_end
    });
    after_previous && (!on_line(position + 1) || (count && !on_line(position + 2)))
}

/// The shared token type of a Transact-SQL token: its literal kind, or what the shared tokenizer reads its text as.
fn token_type(token: &Token, raw: &str) -> TokenType {
    match token.kind {
        TokenKind::Quoted(_) => TokenType::QuotedIdentifier,
        TokenKind::Variable => TokenType::Parameter,
        TokenKind::String { national: true } => TokenType::NationalString,
        TokenKind::String { national: false } => TokenType::String,
        TokenKind::Number(NumberKind::Binary) => TokenType::HexString,
        TokenKind::Number(_) => TokenType::Number,
        TokenKind::Word => shared_type(raw, Dialect::PostgreSQL).unwrap_or(TokenType::Var),
        TokenKind::Op | TokenKind::Char(_) | TokenKind::Fault(_) => {
            shared_type(raw, Dialect::PostgreSQL).unwrap_or(TokenType::Operator)
        }
    }
}
