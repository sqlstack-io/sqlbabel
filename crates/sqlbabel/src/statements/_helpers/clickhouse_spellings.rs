//! ClickHouse: the spelling keys of a statement's tokens, read with its own lexer, telling apart forms the shared tree reads as one.

use std::collections::BTreeSet;

use sqlbabel_parse::clickhouse::scan::main::lex::lex;
use sqlbabel_parse::clickhouse::scan::models::{Token, TokenKind};

use crate::statements::constants::SPELLING;

/// The operators ClickHouse writes two ways, as written, and their spelling keys.
const OPERATORS: &[(&str, &str)] = &[
    ("=", "op_eq"),
    ("==", "op_eq_eq"),
    ("!=", "op_bang_eq"),
    ("<>", "op_lt_gt"),
    ("<=>", "op_spaceship"),
    ("?", "op_question"),
];

/// The keywords a `NOT` or `GLOBAL` before them names another form of, and their keys' stem.
const NEGATABLE: &[(&str, &str)] = &[
    ("IN", "in"),
    ("LIKE", "like"),
    ("ILIKE", "ilike"),
    ("BETWEEN", "between"),
];

/// The `tuple` function's name; ClickHouse reads it in this case only, and `Tuple` is the type.
const TUPLE_FUNCTION: &str = "tuple";

/// The keywords an expression follows, so a `(` after them opens a tuple or a group, not a call's arguments; AND, OR and NOT are also functions' names.
const EXPRESSION_STARTS: &[&str] = &[
    "SELECT", "WHERE", "PREWHERE", "HAVING", "BY", "DISTINCT", "WHEN", "THEN", "ELSE",
];

/// The keywords a parenthesised query starts with.
const QUERY_STARTS: &[&str] = &["SELECT", "WITH"];

/// The bare words ClickHouse reads as float literals.
const FLOAT_WORDS: &[&str] = &["inf", "nan"];

/// The key of a token whose spelling names a form of its own.
fn token_key(token: &Token) -> Option<&'static str> {
    let text = token.value.as_str();
    match token.kind {
        TokenKind::StringLiteral if text.starts_with(['x', 'X']) => Some("hex_string"),
        TokenKind::StringLiteral if text.starts_with(['b', 'B']) => Some("binary_string"),
        TokenKind::StringLiteral => Some("string"),
        TokenKind::HereDoc => Some("heredoc"),
        TokenKind::QuotedIdentifier => Some("quoted_identifier"),
        TokenKind::Comment => Some("comment"),
        TokenKind::Number if text.starts_with("0x") || text.starts_with("0X") => Some("hex_number"),
        TokenKind::Number if text.starts_with("0b") || text.starts_with("0B") => {
            Some("binary_number")
        }
        TokenKind::Number if text.contains(['e', 'E']) => Some("exponent"),
        TokenKind::Number if text.contains('.') => Some("decimal"),
        TokenKind::Number => Some("integer"),
        TokenKind::BareWord
            if FLOAT_WORDS
                .iter()
                .any(|word| word.eq_ignore_ascii_case(text)) =>
        {
            Some("float_word")
        }
        TokenKind::Equals
        | TokenKind::NotEquals
        | TokenKind::Spaceship
        | TokenKind::QuestionMark => OPERATORS
            .iter()
            .find(|(written, _)| *written == text)
            .map(|(_, key)| *key),
        _ => None,
    }
}

/// Whether the token is the bare word `word`, in any case.
fn is_word(token: Option<&Token>, word: &str) -> bool {
    token.is_some_and(|token| {
        token.kind == TokenKind::BareWord && token.value.eq_ignore_ascii_case(word)
    })
}

/// The key of `IN`, `LIKE`, `ILIKE` or `BETWEEN` at `position` with the `NOT` and `GLOBAL` before it: `global_not_in`, `not_like`, `between`.
fn negatable_key(tokens: &[&Token], position: usize) -> Option<String> {
    let token = tokens.get(position).copied();
    let (_, stem) = NEGATABLE.iter().find(|(word, _)| is_word(token, word))?;
    let before = |back: usize| {
        position
            .checked_sub(back)
            .and_then(|index| tokens.get(index))
            .copied()
    };
    let negated = is_word(before(1), "NOT");
    let global = is_word(before(if negated { 2 } else { 1 }), "GLOBAL");
    Some(format!(
        "{}{}{stem}",
        if global { "global_" } else { "" },
        if negated { "not_" } else { "" }
    ))
}

/// The key of `ALL` or `ANY` at `position` taking a subquery after a comparison: `all_subquery`, `any_subquery`.
fn quantifier_key(tokens: &[&Token], position: usize) -> Option<&'static str> {
    let compared = position
        .checked_sub(1)
        .and_then(|index| tokens.get(index))
        .is_some_and(|before| {
            matches!(
                before.kind,
                TokenKind::Equals
                    | TokenKind::NotEquals
                    | TokenKind::Less
                    | TokenKind::Greater
                    | TokenKind::LessOrEquals
                    | TokenKind::GreaterOrEquals
            )
        });
    let opens = tokens
        .get(position + 1)
        .is_some_and(|next| next.kind == TokenKind::OpeningRoundBracket);
    let token = tokens.get(position).copied();
    match (
        compared && opens,
        is_word(token, "ALL"),
        is_word(token, "ANY"),
    ) {
        (true, true, _) => Some("all_subquery"),
        (true, _, true) => Some("any_subquery"),
        _ => None,
    }
}

/// The key of a tuple at `position`, which the shared tree reads one way however it is written: `tuple_call` for `tuple(...)`, `tuple_parens` for a `(` after no name, bracket or IN holding a comma at its own depth and no query.
fn tuple_key(tokens: &[&Token], position: usize) -> Option<&'static str> {
    let token = tokens.get(position)?;
    let next = tokens.get(position + 1);
    if token.kind == TokenKind::BareWord
        && token.value == TUPLE_FUNCTION
        && next.is_some_and(|next| next.kind == TokenKind::OpeningRoundBracket)
    {
        return Some("tuple_call");
    }
    let after_operand = position
        .checked_sub(1)
        .and_then(|index| tokens.get(index))
        .is_some_and(|before| {
            let keyword = EXPRESSION_STARTS
                .iter()
                .any(|word| is_word(Some(before), word));
            matches!(
                before.kind,
                TokenKind::BareWord
                    | TokenKind::QuotedIdentifier
                    | TokenKind::ClosingRoundBracket
                    | TokenKind::ClosingSquareBracket
            ) && !keyword
        });
    if token.kind != TokenKind::OpeningRoundBracket
        || after_operand
        || QUERY_STARTS.iter().any(|word| is_word(next.copied(), word))
    {
        return None;
    }
    let mut depth: usize = 0;
    for inner in &tokens[position..] {
        match inner.kind {
            TokenKind::OpeningRoundBracket | TokenKind::OpeningSquareBracket => depth += 1,
            TokenKind::ClosingRoundBracket | TokenKind::ClosingSquareBracket => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return None;
                }
            }
            TokenKind::Comma if depth == 1 => return Some("tuple_parens"),
            _ => {}
        }
    }
    None
}

/// The key of a `CAST(` call at `position`, which the shared tree reads one way however its target is written: `cast_as` for `CAST(x AS T)`, `cast_comma` for `CAST(x, 'T')`.
fn cast_key(tokens: &[&Token], position: usize) -> Option<&'static str> {
    let opens = tokens
        .get(position + 1)
        .is_some_and(|next| next.kind == TokenKind::OpeningRoundBracket);
    if !opens || !is_word(tokens.get(position).copied(), "CAST") {
        return None;
    }
    let mut depth: usize = 0;
    for inner in &tokens[position + 1..] {
        match inner.kind {
            TokenKind::OpeningRoundBracket | TokenKind::OpeningSquareBracket => depth += 1,
            TokenKind::ClosingRoundBracket | TokenKind::ClosingSquareBracket => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return None;
                }
            }
            TokenKind::Comma if depth == 1 => return Some("cast_comma"),
            TokenKind::BareWord if depth == 1 && inner.value.eq_ignore_ascii_case("AS") => {
                return Some("cast_as");
            }
            _ => {}
        }
    }
    None
}

/// The key of the token at `position` that only a spelling shows: `dot_index` for a tuple element read by `.N` after an operand, `signed_alias` for `SIGNED` or `UNSIGNED` after a type name, `empty_array` for `[]`.
fn written_key(tokens: &[&Token], position: usize) -> Option<&'static str> {
    let token = tokens.get(position)?;
    let before = position
        .checked_sub(1)
        .and_then(|index| tokens.get(index))
        .copied();
    let next = tokens.get(position + 1).copied();
    let after_operand = before.is_some_and(|before| {
        matches!(
            before.kind,
            TokenKind::BareWord
                | TokenKind::QuotedIdentifier
                | TokenKind::ClosingRoundBracket
                | TokenKind::ClosingSquareBracket
        )
    });
    match token.kind {
        TokenKind::Dot
            if after_operand
                && next.is_some_and(|next| {
                    next.kind == TokenKind::Number
                        && next.value.bytes().all(|byte| byte.is_ascii_digit())
                }) =>
        {
            Some("dot_index")
        }
        TokenKind::BareWord
            if ["SIGNED", "UNSIGNED"]
                .iter()
                .any(|word| token.value.eq_ignore_ascii_case(word))
                && before.is_some_and(|before| {
                    before.kind == TokenKind::BareWord && !before.value.eq_ignore_ascii_case("AS")
                }) =>
        {
            Some("signed_alias")
        }
        TokenKind::OpeningSquareBracket
            if next.is_some_and(|next| next.kind == TokenKind::ClosingSquareBracket) =>
        {
            if after_operand
                && tokens
                    .get(position + 2)
                    .is_some_and(|t| t.kind == TokenKind::Dot)
            {
                Some("json_array_path")
            } else {
                Some("empty_array")
            }
        }
        _ => None,
    }
}

/// Source spellings that share a tree or currently parse as opaque commands.
fn query_key(tokens: &[&Token]) -> Option<&'static str> {
    let word = |index: usize, text: &str| is_word(tokens.get(index).copied(), text);
    let kind = |index: usize| tokens.get(index).map(|token| token.kind);
    let open = Some(TokenKind::OpeningRoundBracket);
    if word(0, "LIMIT") && kind(1) == Some(TokenKind::Number) {
        return match kind(2) {
            Some(TokenKind::Comma) if word(4, "BY") => Some("limit_by"),
            Some(TokenKind::Comma) => Some("limit_comma"),
            _ if word(2, "OFFSET") && word(4, "BY") => Some("limit_by"),
            _ if word(2, "OFFSET") => Some("limit_offset"),
            _ if word(2, "BY") => Some("limit_by"),
            None | Some(TokenKind::ClosingRoundBracket) => Some("limit_count"),
            _ => None,
        };
    }
    if word(0, "LOOP") && kind(1) == open {
        return match kind(3) {
            Some(TokenKind::Comma) => Some("loop_pair"),
            Some(TokenKind::Dot) => Some("loop_qualified"),
            Some(TokenKind::OpeningRoundBracket) => Some("loop_call"),
            Some(TokenKind::ClosingRoundBracket) => Some("loop_table"),
            _ => None,
        };
    }
    if word(0, "SELECT") && word(1, "TOP") && kind(2) == Some(TokenKind::Number) {
        return Some(if tokens[2].value.contains('.') {
            "top_fraction"
        } else {
            "top_count"
        });
    }
    if word(0, "SPARKBAR") && kind(1) == open {
        return match tokens[0].value.as_str() {
            "sparkBar" => Some("spark_bar_mixed"),
            "sparkbar" => Some("spark_bar_lower"),
            _ => None,
        };
    }
    match kind(0)? {
        TokenKind::Asterisk if word(1, "EXCEPT") && kind(2) == open => Some("star_except"),
        TokenKind::Asterisk if word(1, "APPLY") && kind(2) == open => Some("star_apply"),
        TokenKind::Asterisk if word(1, "REPLACE") && kind(2) == open => Some("star_replace"),
        TokenKind::OpeningRoundBracket if word(1, "FROM") => Some("from_first"),
        TokenKind::OpeningRoundBracket if word(1, "ALL") => Some("aggregate_all"),
        _ if word(0, "SELECT") && word(1, "ALL") => Some("select_all"),
        _ if word(0, "VIEW") && kind(1) == open && word(2, "SELECT") => Some("view_query"),
        _ if word(0, "GROUPING") && kind(1) == open => Some("grouping_call"),
        _ if word(0, "OFFSET") && (word(2, "ROW") || word(2, "ROWS")) => Some("offset_rows"),
        _ if word(0, "COLLATE") && kind(1) == Some(TokenKind::StringLiteral) => Some("collate"),
        _ => None,
    }
}

/// The spelling keys of `sql`'s tokens: literal spellings, operators written two ways, comments, `[GLOBAL] [NOT] IN` and its kin, `IS NOT DISTINCT FROM`, a quantified comparison, how a tuple or a `CAST` target is written, a tuple element by index, a signed integer alias and an empty array.
pub(crate) fn clickhouse_token_spellings(sql: &str) -> BTreeSet<String> {
    let all: Vec<Token> = lex(sql);
    let mut keys: BTreeSet<String> = all
        .iter()
        .filter_map(token_key)
        .map(str::to_owned)
        .collect();
    let tokens: Vec<&Token> = all
        .iter()
        .filter(|token| token.kind.is_significant())
        .collect();
    for position in 0..tokens.len() {
        keys.extend(negatable_key(&tokens, position));
        keys.extend(quantifier_key(&tokens, position).map(str::to_owned));
        keys.extend(tuple_key(&tokens, position).map(str::to_owned));
        keys.extend(cast_key(&tokens, position).map(str::to_owned));
        keys.extend(written_key(&tokens, position).map(str::to_owned));
        keys.extend(query_key(&tokens[position..]).map(str::to_owned));
        let follows =
            |offset: usize, word: &str| is_word(tokens.get(position + offset).copied(), word);
        if follows(0, "IS") && follows(1, "NOT") && follows(2, "DISTINCT") && follows(3, "FROM") {
            keys.insert("is_not_distinct_from".to_owned());
        }
    }
    keys.into_iter()
        .map(|key| format!("{SPELLING}{key}"))
        .collect()
}
