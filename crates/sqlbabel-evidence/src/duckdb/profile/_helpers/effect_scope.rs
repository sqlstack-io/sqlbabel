//! DuckDB effect cases use local statements, in-memory databases and isolated CSV inputs.

use sqlbabel_syntax_duckdb::scan::main::scan::scan;
use sqlbabel_syntax_duckdb::scan::models::{StringPrefix, Token, TokenKind};

use crate::cases::models::CaseDefinition;
use crate::duckdb::profile::constants::{
    EFFECT_STATEMENTS, MEMORY_DATABASE, OBJECT_KINDS, OBJECT_MODIFIERS, OBJECT_STATEMENTS,
    OUTSIDE_WORDS, PATH_CHARACTERS, READER_PREFIX, RELATION_WORDS, SCAN_SUFFIX, SEPARATOR,
    SESSION_STATEMENTS, STAGED_CSV_COPY, VARIABLE_STATEMENTS, VARIABLE_WORD,
};

/// Metadata reads and plans cannot follow a WITH clause in DuckDB.
pub(crate) fn utility_query(sql: &str) -> bool {
    if !sql.split_whitespace().next().is_some_and(|head| {
        matches!(
            head.to_ascii_uppercase().as_str(),
            "CALL" | "PRAGMA" | "EXPLAIN"
        )
    }) {
        return false;
    }
    let tokens = scan(sql);
    let words: Vec<String> = tokens
        .iter()
        .map(|token| token.value.to_ascii_uppercase())
        .collect();
    let names: Vec<&str> = words.iter().map(String::as_str).collect();
    match names.as_slice() {
        ["PRAGMA", "SHOW_TABLES"] => tokens.iter().all(|token| token.kind == TokenKind::Word),
        ["CALL", "PRAGMA_TABLE_INFO", "(", _, ")"] | ["PRAGMA", "TABLE_INFO", "(", _, ")"] => {
            matches!(tokens[1].kind, TokenKind::Word)
                && matches!(tokens[2].kind, TokenKind::Char('('))
                && matches!(tokens[3].kind, TokenKind::String(_))
                && matches!(tokens[4].kind, TokenKind::Char(')'))
        }
        ["EXPLAIN", "SELECT", ..]
        | ["EXPLAIN", "ANALYZE", "SELECT", ..]
        | ["EXPLAIN", "(", "SQL", ")", "SELECT", ..] => tokens.iter().all(|token| {
            matches!(
                token.kind,
                TokenKind::Word
                    | TokenKind::Number
                    | TokenKind::Op
                    | TokenKind::Char('(' | ')' | ',')
            ) && !reaches_outside(token)
        }),
        _ => false,
    }
}

/// Why `case`'s setup or statements could reach outside the in-memory database it runs in.
pub(crate) fn effect_scope_problems(label: &str, case: &CaseDefinition) -> Vec<String> {
    let Some(effect) = &case.effect else {
        return Vec::new();
    };
    let mut setup = case.setup.as_slice();
    let mut statements = effect.statements.as_slice();
    if let Some((first, rest)) = statements.split_first()
        && first.split_whitespace().next().is_some_and(|word| {
            matches!(
                word.to_ascii_uppercase().as_str(),
                "ATTACH" | "DETACH" | "COPY"
            )
        })
    {
        let tokens = scan(first);
        if memory_alias(&tokens).is_some()
            || (rest.is_empty()
                && regex::Regex::new(STAGED_CSV_COPY).is_ok_and(|pattern| pattern.is_match(first)))
        {
            statements = rest;
        } else if let Some((last, earlier)) = setup.split_last()
            && let Some(alias) = memory_alias(&scan(last))
            && uses_attachment(&tokens, alias)
        {
            setup = earlier;
            statements = rest;
        }
    }
    setup
        .iter()
        .chain(statements)
        .filter_map(|statement| {
            let reason = statement_problem(&scan(statement))?;
            Some(format!("{label}: `{statement}` {reason}"))
        })
        .collect()
}

/// Accept the literal in-memory database only, without a path, storage type or extension options.
fn memory_alias(tokens: &[Token]) -> Option<&str> {
    let [attach, database, keyword, alias, options @ ..] = tokens else {
        return None;
    };
    let read_write = matches!(options, [open, mode, close]
        if open.kind == TokenKind::Char('(') && close.kind == TokenKind::Char(')')
        && mode.kind == TokenKind::Word && mode.value.eq_ignore_ascii_case("READ_WRITE"));
    (attach.kind == TokenKind::Word
        && attach.value.eq_ignore_ascii_case("ATTACH")
        && database.kind == TokenKind::String(StringPrefix::Plain)
        && database.value == MEMORY_DATABASE
        && keyword.kind == TokenKind::Word
        && keyword.value.eq_ignore_ascii_case("AS")
        && alias.kind == TokenKind::Word
        && (options.is_empty() || read_write))
        .then_some(alias.value.as_str())
}

/// A setup attachment must be the database the first operation detaches or copies the local schema into.
fn uses_attachment(tokens: &[Token], alias: &str) -> bool {
    let words: Vec<String> = tokens
        .iter()
        .map(|token| token.value.to_ascii_uppercase())
        .collect();
    let names: Vec<&str> = words.iter().map(String::as_str).collect();
    match names.as_slice() {
        ["DETACH", name] => {
            tokens.iter().all(|t| t.kind == TokenKind::Word) && name.eq_ignore_ascii_case(alias)
        }
        [
            "COPY",
            "FROM",
            "DATABASE",
            "MEMORY",
            "TO",
            name,
            "(",
            "SCHEMA",
            ")",
        ] => {
            tokens[..6].iter().all(|t| t.kind == TokenKind::Word)
                && tokens[6].kind == TokenKind::Char('(')
                && tokens[7].kind == TokenKind::Word
                && tokens[8].kind == TokenKind::Char(')')
                && name.eq_ignore_ascii_case(alias)
        }
        _ => false,
    }
}

/// Why one statement's tokens are outside the allow-list, if they are; anything not recognised is outside it.
fn statement_problem(tokens: &[Token]) -> Option<String> {
    if let Some(token) = tokens
        .iter()
        .find(|token| matches!(token.kind, TokenKind::Fault(_) | TokenKind::Char(SEPARATOR)))
    {
        return Some(format!(
            "holds `{}`, which DuckDB's scanner does not read as one statement",
            token.value
        ));
    }
    let words: Vec<String> = tokens
        .iter()
        .map(|token| match token.kind {
            TokenKind::Word => token.value.to_ascii_uppercase(),
            _ => String::new(),
        })
        .collect();
    let first = match words.first() {
        Some(first) if !first.is_empty() => first.as_str(),
        _ => return Some("starts with no statement keyword".to_owned()),
    };
    let variable = VARIABLE_STATEMENTS.contains(&first)
        && words.get(1).map(String::as_str) == Some(VARIABLE_WORD);
    let local = match words
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["UPDATE", "EXTENSIONS", "SET", ..] => true,
        ["UPDATE", "EXTENSIONS", ..] => {
            return Some("updates extensions outside the case".to_owned());
        }
        ["COMMENT", "ON", "COLUMN" | "TABLE" | "SCHEMA", ..] => true,
        ["CHECKPOINT"] | ["RESET", "DEFAULT_ORDER" | "TIMEZONE"] => return None,
        ["PRAGMA" | "SET", "TIMEZONE", _, _]
            if matches!(tokens[2].value.to_ascii_uppercase().as_str(), "TO" | "=")
                && matches!(tokens[3].kind, TokenKind::String(StringPrefix::Plain)) =>
        {
            return None;
        }
        ["PRAGMA" | "SET", "DEFAULT_ORDER", _, _]
            if matches!(tokens[2].value.to_ascii_uppercase().as_str(), "TO" | "=")
                && matches!(tokens[3].kind, TokenKind::String(_))
                && matches!(
                    tokens[3].value.to_ascii_uppercase().as_str(),
                    "ASC" | "DESC"
                ) =>
        {
            return None;
        }
        ["USE", schema] => !schema.is_empty(),
        ["USE", "MEMORY", "", schema] => {
            tokens[2].kind == TokenKind::Char('.') && !schema.is_empty()
        }
        ["ANALYZE" | "VACUUM"] | ["VACUUM", "ANALYZE" | "FULL", ..] => true,
        ["WITH", _, "AS", _, "DELETE" | "UPDATE" | "INSERT", ..] => {
            tokens[3].kind == TokenKind::Char('(') && returning_consumer(tokens, &words)
        }
        _ => false,
    };
    if !EFFECT_STATEMENTS.contains(&first)
        && !SESSION_STATEMENTS.contains(&first)
        && !variable
        && !local
    {
        return Some(format!(
            "is a {first} statement, which an effect case may not run"
        ));
    }
    if OBJECT_STATEMENTS.contains(&first) {
        let kind = words
            .iter()
            .skip(1)
            .find(|word| !OBJECT_MODIFIERS.contains(&word.as_str()))
            .map_or("", String::as_str);
        if !OBJECT_KINDS.contains(&kind) {
            return Some(format!(
                "acts on a {kind} object, which an effect case may not {}",
                first.to_ascii_lowercase()
            ));
        }
    }
    if let Some(token) = tokens.iter().find(|token| reaches_outside(token)) {
        return Some(format!(
            "names `{}`, which reaches outside the case",
            token.value
        ));
    }
    let read = tokens
        .windows(2)
        .zip(words.windows(2))
        .find(|(pair, names)| {
            RELATION_WORDS.contains(&names[0].as_str())
                && matches!(pair[1].kind, TokenKind::String(_) | TokenKind::DollarString)
        });
    read.map(|(pair, _)| {
        format!(
            "reads `{}` as a table, which DuckDB reads from a file",
            pair[1].value
        )
    })
}

/// Allow a local INSERT or a simple projection over the returned rows, never another data source.
fn returning_consumer(tokens: &[Token], words: &[String]) -> bool {
    let mut depth = 0;
    let mut returning = false;
    for (index, token) in tokens.iter().enumerate().skip(3) {
        match token.kind {
            TokenKind::Char('(') => depth += 1,
            TokenKind::Char(')') if depth == 1 => {
                let tail = &words[index + 1..];
                if matches!(tail.first().map(String::as_str), Some("INSERT")) {
                    return returning;
                }
                let [select, projection @ .., from, relation] = tail else {
                    return false;
                };
                return returning
                    && matches!(select.as_str(), "SELECT")
                    && matches!(from.as_str(), "FROM")
                    && !relation.is_empty()
                    && relation == &words[1]
                    && !projection.is_empty()
                    && tokens[index + 2..tokens.len() - 2].iter().all(|item| {
                        matches!(item.kind, TokenKind::Word | TokenKind::Number)
                            || matches!(item.value.as_str(), "+" | "-" | "*")
                                && item.kind == TokenKind::Op
                    });
            }
            TokenKind::Char(')') => depth -= 1,
            _ if depth == 1 && matches!(words[index].as_str(), "RETURNING") => returning = true,
            _ => {}
        }
    }
    false
}

/// Whether a word or quoted name reaches outside the case: a word the list names, a file reader or scan, or a quoted name holding a path.
fn reaches_outside(token: &Token) -> bool {
    let word = token.value.to_ascii_lowercase();
    match token.kind {
        TokenKind::Word => {
            OUTSIDE_WORDS.contains(&word.as_str())
                || word.starts_with(READER_PREFIX)
                || word.ends_with(SCAN_SUFFIX)
        }
        TokenKind::Quoted => {
            OUTSIDE_WORDS.contains(&word.as_str())
                || word.starts_with(READER_PREFIX)
                || word.ends_with(SCAN_SUFFIX)
                || word.contains(PATH_CHARACTERS)
        }
        _ => false,
    }
}
