//! SQLite: the spelling keys of a statement's tokens, read with its own scanner, telling apart forms the shared tree reads as one.

use std::collections::BTreeSet;

use sqlbabel_parse::sqlite::scan::main::scan::scan;
use sqlbabel_parse::sqlite::scan::models::{NumberKind, Quote, Token, TokenKind};
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::statements::constants::SPELLING;

/// The date and time functions that take modifiers, each with the arguments it takes before its first modifier.
const MODIFIED_DATE_FUNCTIONS: &[(&str, usize)] = &[
    ("DATE", 1),
    ("TIME", 1),
    ("DATETIME", 1),
    ("JULIANDAY", 1),
    ("UNIXEPOCH", 1),
    ("STRFTIME", 2),
];

/// The functions SQLite's aggregate-function page names, as the catalogue's forms of that page call them.
pub(crate) const AGGREGATE_PAGE_FUNCTIONS: &[&str] = &[
    "AVG",
    "COUNT",
    "GROUP_CONCAT",
    "MAX",
    "MEDIAN",
    "MIN",
    "PERCENTILE",
    "PERCENTILE_CONT",
    "PERCENTILE_DISC",
    "STRING_AGG",
    "SUM",
    "TOTAL",
];

/// The aggregate-page functions that are aggregates only with one argument; with more, SQLite calls its scalar function of the same name.
const SINGLE_ARGUMENT_AGGREGATES: &[&str] = &["MAX", "MIN"];

/// The keywords that may lead a join's `JOIN`, in any order.
const JOIN_KEYWORDS: &[&str] = &[
    "CROSS", "FULL", "INNER", "LEFT", "NATURAL", "OUTER", "RIGHT",
];

/// The operators SQLite writes two ways, as written, and their spelling keys.
const OPERATORS: &[(&str, &str)] = &[("==", "op_eq_eq"), ("!=", "op_bang_eq")];

/// The keywords whose spelling names a form of its own: the null tests and the literal keywords.
const KEYWORDS: &[(&str, &str)] = &[
    ("ISNULL", "isnull"),
    ("NOTNULL", "notnull"),
    ("TRUE", "true"),
    ("FALSE", "false"),
    ("CURRENT_DATE", "current_date"),
    ("CURRENT_TIME", "current_time"),
    ("CURRENT_TIMESTAMP", "current_timestamp"),
];

/// The keywords that end a `FROM` clause written at their own depth of parentheses.
const FROM_ENDS: &[&str] = &[
    "WHERE",
    "GROUP",
    "HAVING",
    "ORDER",
    "LIMIT",
    "WINDOW",
    "UNION",
    "INTERSECT",
    "EXCEPT",
    "RETURNING",
];

/// The keywords a subquery read as a relation starts with.
const SUBQUERY_STARTS: &[&str] = &["SELECT", "VALUES", "WITH"];

/// The words a window frame's `ROWS`, `RANGE` or `GROUPS` comes before.
const FRAME_STARTS: &[&str] = &["BETWEEN", "UNBOUNDED", "CURRENT"];

/// The keys of the comments in the text between two tokens.
fn comments(gap: &str) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = Vec::new();
    if gap.contains("--") {
        keys.push("line_comment");
    }
    if gap.contains("/*") {
        keys.push("block_comment");
    }
    keys
}

/// The key of a token whose spelling names a form.
fn token_key(token: &Token, text: &str) -> Option<&'static str> {
    match token.kind {
        TokenKind::Quoted(Quote::Double) => Some("quoted_double"),
        TokenKind::Quoted(Quote::Backtick) => Some("quoted_backtick"),
        TokenKind::Quoted(Quote::Bracket) => Some("quoted_bracket"),
        TokenKind::String => Some("string"),
        TokenKind::Blob => Some("blob"),
        TokenKind::Number(NumberKind::Separated | NumberKind::Misseparated) => {
            Some("digit_separator")
        }
        TokenKind::Number(NumberKind::Integer)
            if text.len() > 1 && text[1..].starts_with(['x', 'X']) =>
        {
            Some("hex_integer")
        }
        TokenKind::Number(NumberKind::Integer) => Some("integer"),
        TokenKind::Number(NumberKind::Float) if text.starts_with('.') || text.ends_with('.') => {
            Some("fraction")
        }
        TokenKind::Number(NumberKind::Float) if text.contains(['e', 'E']) => Some("exponent"),
        TokenKind::Number(NumberKind::Float) => Some("decimal"),
        TokenKind::Op(_) => OPERATORS
            .iter()
            .find(|(written, _)| *written == text)
            .map(|(_, key)| *key),
        TokenKind::Keyword(_) => KEYWORDS
            .iter()
            .find(|(written, _)| written.eq_ignore_ascii_case(text))
            .map(|(_, key)| *key),
        _ => None,
    }
}

/// Whether the token is the word `word`, a keyword or a name.
fn is_name(token: Option<&Token>, word: &str) -> bool {
    token.is_some_and(|token| {
        matches!(token.kind, TokenKind::Keyword(_) | TokenKind::Ident)
            && token.value.eq_ignore_ascii_case(word)
    })
}

/// The keys of the clauses a token starts that the shared tree does not tell apart: an aggregate's `FILTER (WHERE ...)` and, `in_window` directly inside a window's parentheses, a frame's `ROWS`, `RANGE` or `GROUPS`.
fn clause_key(tokens: &[Token], position: usize, in_window: bool) -> Option<&'static str> {
    let token = tokens.get(position);
    let next = tokens.get(position + 1);
    if is_name(token, "FILTER")
        && next.is_some_and(|next| next.kind == TokenKind::Op("LP"))
        && is_word(tokens.get(position + 2), "WHERE")
    {
        return Some("aggregate_filter");
    }
    let frame = ["ROWS", "RANGE", "GROUPS"]
        .iter()
        .any(|word| is_name(token, word));
    let starts = next.is_some_and(|next| {
        matches!(next.kind, TokenKind::Number(_))
            || FRAME_STARTS.iter().any(|word| is_name(Some(next), word))
    });
    (in_window && frame && starts).then_some("window_frame")
}

/// The key of a `(` at `position` that opens a subquery read as a relation: after `FROM`, `JOIN` or a comma of a `FROM` clause, before `SELECT`, `VALUES` or `WITH`.
fn subquery_key(tokens: &[Token], position: usize, in_from: bool) -> Option<&'static str> {
    let before = position.checked_sub(1).and_then(|index| tokens.get(index));
    let distinct = position
        .checked_sub(2)
        .is_some_and(|index| is_word(tokens.get(index), "DISTINCT"));
    let relation = (is_word(before, "FROM") && !distinct)
        || is_word(before, "JOIN")
        || (in_from && before.is_some_and(|before| before.kind == TokenKind::Op("COMMA")));
    let query = SUBQUERY_STARTS
        .iter()
        .any(|word| is_word(tokens.get(position + 1), word));
    (relation && query).then_some("from_subquery")
}

/// Whether the token is the keyword `word`.
fn is_word(token: Option<&Token>, word: &str) -> bool {
    token.is_some_and(|token| {
        matches!(token.kind, TokenKind::Keyword(_)) && token.value.eq_ignore_ascii_case(word)
    })
}

/// The spelling keys of SQLite `sql`: how its names, literals, numbers and comments are written, the operators it writes two ways, the postfix `NOT NULL` test, a comma joining relations in a `FROM`, a subquery read as a relation, an aggregate's `FILTER`, a window frame and a `JOIN` led by a join keyword.
pub(crate) fn sqlite_token_spellings(sql: &str) -> BTreeSet<String> {
    let tokens: Vec<Token> = scan(sql)
        .into_iter()
        .filter(|token| token.kind != TokenKind::Fault)
        .collect();
    let mut keys: BTreeSet<&str> = BTreeSet::new();
    let mut previous_end = 0;
    let mut depth: usize = 0;
    let mut from_depths: Vec<usize> = Vec::new();
    let mut window_clauses: Vec<usize> = Vec::new();
    let mut window_depths: Vec<usize> = Vec::new();
    for (position, token) in tokens.iter().enumerate() {
        let before = position.checked_sub(1).and_then(|index| tokens.get(index));
        match token.kind {
            TokenKind::Op("LP") => {
                let in_from = from_depths.last() == Some(&depth);
                if let Some(key) = subquery_key(&tokens, position, in_from) {
                    keys.insert(key);
                }
                let opens_window = is_name(before, "OVER")
                    || (is_word(before, "AS") && window_clauses.last() == Some(&depth));
                depth += 1;
                if opens_window {
                    window_depths.push(depth);
                }
            }
            TokenKind::Op("RP") => {
                depth = depth.saturating_sub(1);
                from_depths.retain(|from| *from <= depth);
                window_clauses.retain(|window| *window <= depth);
                window_depths.retain(|window| *window <= depth);
            }
            TokenKind::Op("COMMA") if from_depths.last() == Some(&depth) => {
                keys.insert("from_comma");
            }
            _ if is_word(Some(token), "FROM") && !is_word(before, "DISTINCT") => {
                from_depths.push(depth);
            }
            _ if is_word(Some(token), "WINDOW") => {
                from_depths.retain(|from| *from != depth);
                window_clauses.push(depth);
            }
            _ if FROM_ENDS.iter().any(|word| is_word(Some(token), word)) => {
                from_depths.retain(|from| *from != depth);
                window_clauses.retain(|window| *window != depth);
            }
            _ => {}
        }
        if let Some(key) = clause_key(&tokens, position, window_depths.last() == Some(&depth)) {
            keys.insert(key);
        }
        keys.extend(comments(
            sql.get(previous_end..token.start).unwrap_or_default(),
        ));
        previous_end = token.end;
        let text = sql.get(token.start..token.end).unwrap_or_default();
        if let Some(key) = token_key(token, text) {
            keys.insert(key);
        }
        if is_word(Some(token), "JOIN") && JOIN_KEYWORDS.iter().any(|word| is_word(before, word)) {
            keys.insert("join_keyword");
        }
        if is_word(Some(token), "NOT")
            && is_word(tokens.get(position + 1), "NULL")
            && !is_word(before, "IS")
        {
            keys.insert("not_null");
        }
    }
    keys.extend(comments(sql.get(previous_end..).unwrap_or_default()));
    keys.into_iter()
        .map(|key| format!("{SPELLING}{key}"))
        .collect()
}

/// The spelling keys of a SQLite statement's tree: `date_modifier` when a date and time function is called with a modifier, `call_arguments` for a call written with parentheses, and `aggregate_call` for a call, outside a window, of a function the aggregate-function page names (MAX and MIN only with one argument).
pub(crate) fn sqlite_tree_spellings(statement: &Expression) -> BTreeSet<String> {
    let windowed: Vec<&Expression> = statement
        .find_all(|node| matches!(node, Expression::WindowFunction(_)))
        .into_iter()
        .filter_map(|node| match node {
            Expression::WindowFunction(window) => Some(&window.this),
            _ => None,
        })
        .collect();
    let mut keys: BTreeSet<String> = BTreeSet::new();
    for node in statement.dfs() {
        let (name, args, parenthesised) = match node {
            Expression::Function(call) => (&call.name, &call.args, !call.no_parens),
            Expression::AggregateFunction(call) => (&call.name, &call.args, true),
            _ => continue,
        };
        let modified = MODIFIED_DATE_FUNCTIONS
            .iter()
            .any(|(date, before)| name.eq_ignore_ascii_case(date) && args.len() > *before);
        let aggregate = AGGREGATE_PAGE_FUNCTIONS
            .iter()
            .any(|aggregate| name.eq_ignore_ascii_case(aggregate))
            && (args.len() == 1
                || !SINGLE_ARGUMENT_AGGREGATES
                    .iter()
                    .any(|single| name.eq_ignore_ascii_case(single)))
            && !windowed.iter().any(|window| std::ptr::eq(*window, node));
        for (holds, key) in [
            (modified, "date_modifier"),
            (parenthesised, "call_arguments"),
            (aggregate, "aggregate_call"),
        ] {
            if holds {
                keys.insert(format!("{SPELLING}{key}"));
            }
        }
    }
    keys
}
