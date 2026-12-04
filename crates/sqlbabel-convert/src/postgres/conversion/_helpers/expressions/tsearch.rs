//! `tsvector` and `tsquery` as tsvector.c, tsvector_parser.c, tsquery.c, tsquery_op.c, tsquery_cleanup.c and tsvector_op.c read, write, combine and match them, without a text search configuration. A tsvector is a sorted list of its lexemes, each with its positions as `weight << 14 | position`; a tsquery is PostgreSQL's text of it, its top operator's priority and its nodes in postfix order, so combining two is concatenation and matching or writing one is a single `list_reduce` over a stack. A constant is read at convert time; a constant query without a phrase matches through plain boolean SQL.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::rejected;
use crate::postgres::conversion::_helpers::expressions::json::record_field;
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::expressions::network::plain;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    outside_function, refused_function, refused_syntax,
};
use crate::postgres::conversion::constants::{
    TEXT_SEARCH_MATCH_SYNTAX, TEXT_SEARCH_RULE, TS_QUERY, TS_VECTOR,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType, QueryNode};

/// The bytes C's `isspace` takes in the C locale.
const C_SPACE: &[char] = &[' ', '\t', '\n', '\x0B', '\x0C', '\r'];
/// The characters that end a tsquery operand: `ISOPERATOR`.
const QUERY_OPERATORS: &[char] = &['!', '&', '|', '(', ')', '<'];
/// The largest position, `MAXENTRYPOS - 1`, which larger ones become.
const MAX_POSITION: u16 = 16383;
/// The most positions a lexeme keeps, `MAXNUMPOS`.
const MAX_POSITIONS: usize = 256;
/// The longest lexeme in bytes, `MAXSTRLEN`.
const MAX_LEXEME_BYTES: usize = 2047;
/// The largest phrase distance, `MAXENTRYPOS`.
const MAX_DISTANCE: u16 = 16384;
/// The deepest operator stack `makepol` keeps, `STACKDEPTH`.
const MAX_OPERATORS: usize = 32;
/// The deepest parenthesis nesting this reader follows, each level a call of `makepol`; deeper text is left unread rather than risk the converter's stack.
const MAX_NESTING: usize = 256;
/// The most digits of a position this reader takes, below where C's `atoi` overflows.
const POSITION_DIGITS: usize = 9;
/// The bits a weight is shifted by above its position.
const WEIGHT_SHIFT: u32 = 14;
/// Each operator's priority, `tsearch_op_priority`, and a lexeme's, above them all.
const NOT_PRIORITY: u8 = 4;
const PHRASE_PRIORITY: u8 = 3;
const AND_PRIORITY: u8 = 2;
const OR_PRIORITY: u8 = 1;
const OPERAND_PRIORITY: u8 = 5;
/// The functions this module converts, and `!!`, which since PostgreSQL 14 is only the tsquery NOT.
const TEXT_SEARCH_FUNCTIONS: &[&str] = &[
    "!!",
    "numnode",
    "querytree",
    "setweight",
    "strip",
    "ts_delete",
    "tsvector_to_array",
    "array_to_tsvector",
    "tsquery_phrase",
    "ts_rewrite",
    "ts_filter",
];
/// The set-returning call this module converts.
const UNNEST: &str = "unnest";
/// The error the phrase distance past its limit raises, as `parse_phrase_operator` and `tsquery_phrase_distance` word it.
const DISTANCE_ERROR: &str =
    "distance in phrase operator must be an integer value between zero and 16384 inclusive";

/// What C's `isspace` matches in the C locale, as a regular expression class.
const SPACE_CLASS: &str = r"[ \t\n\x0B\f\r]";
/// A quoted lexeme, a quote inside doubled or escaped.
const QUOTED_LEXEME: &str = r"'(?:[^'\\]|''|\\.)*'";
/// An unquoted tsvector lexeme, which white space and a colon end.
const VECTOR_WORD: &str = r"(?:[^ \t\n\x0B\f\r:'\\]|\\.)(?:[^ \t\n\x0B\f\r:\\]|\\.)*";
/// A tsvector lexeme's positions as gettoken_tsvector reads them: digits, then any `D` and digits it skips, then at most one other weight and digits it skips.
const VECTOR_POSITIONS: &str = r"[0-9]{1,9}(?:[dD][0-9dD]*)?(?:[A-Ca-c*][0-9]*)?(?:,[0-9]{1,9}(?:[dD][0-9dD]*)?(?:[A-Ca-c*][0-9]*)?)*";
/// An unquoted tsquery operand, which white space, an operator and a colon end.
const QUERY_WORD: &str = r"(?:[^ \t\n\x0B\f\r!&|()<:'\\]|\\.)(?:[^ \t\n\x0B\f\r!&|()<:\\]|\\.)*";
/// A tsquery node while text is read: as `TS_QUERY`'s nodes, with kind 5 for `(`, 6 for `)` and room for a distance past the largest.
const READ_NODE: &str = "STRUCT(k UTINYINT, d INTEGER, l VARCHAR, w UTINYINT, x BOOLEAN)";
/// A tsquery node as `TS_QUERY` holds it.
const QUERY_NODE: &str = "STRUCT(k UTINYINT, d USMALLINT, l VARCHAR, w UTINYINT, x BOOLEAN)";
/// The errors text raises where no rule shows how PostgreSQL reads it, such as a quoted lexeme with no space after it.
const UNREAD_TSVECTOR_ERROR: &str = "no rule reads this text as PostgreSQL reads a tsvector";
const UNREAD_TSQUERY_ERROR: &str = "no rule reads this text as PostgreSQL reads a tsquery";

/// A text search constant read from text: its value, rejected with PostgreSQL's message, or `None` where PostgreSQL raises a syntax or size error, which the caller refuses.
enum Read<T> {
    Value(T),
    Rejected(String),
}

/// A lexeme read as `gettoken_tsvector` reads one, from `at` in `text`: the lexeme and the index after it, `None` for a syntax error. `query` reads as the tsquery parser does, where an operator ends the lexeme and a colon its modifiers.
fn lexeme(text: &[char], mut at: usize, query: bool) -> Option<(String, usize)> {
    let mut word = String::new();
    if text.get(at) == Some(&'\'') {
        at += 1;
        loop {
            match text.get(at)? {
                '\'' if text.get(at + 1) == Some(&'\'') => {
                    word.push('\'');
                    at += 2;
                }
                '\'' => {
                    at += 1;
                    break;
                }
                '\\' => {
                    word.push(*text.get(at + 1)?);
                    at += 2;
                }
                c => {
                    word.push(*c);
                    at += 1;
                }
            }
        }
    } else {
        if query && QUERY_OPERATORS.contains(text.get(at)?) {
            return None;
        }
        while let Some(c) = text.get(at) {
            match c {
                c if C_SPACE.contains(c) || *c == ':' => break,
                c if query && QUERY_OPERATORS.contains(c) => break,
                '\\' => {
                    word.push(*text.get(at + 1)?);
                    at += 2;
                }
                c => {
                    word.push(*c);
                    at += 1;
                }
            }
        }
    }
    (!word.is_empty() && word.len() <= MAX_LEXEME_BYTES).then_some((word, at))
}

/// The positions after a lexeme's colon, from `at`, as `gettoken_tsvector` reads them: each `weight << 14 | position` and the index after them, `None` for a syntax error.
fn positions(text: &[char], mut at: usize) -> Option<(Vec<u16>, usize)> {
    let mut read: Vec<u16> = Vec::new();
    loop {
        let digits = text
            .get(at..)?
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count();
        if digits == 0 || digits > POSITION_DIGITS {
            return None;
        }
        let number: String = text.get(at..at + digits)?.iter().collect();
        let Ok(number) = number.parse::<u32>() else {
            return None;
        };
        let position = u16::try_from(number.min(u32::from(MAX_POSITION))).unwrap_or(MAX_POSITION);
        if position == 0 {
            return None;
        }
        at += digits;
        let mut weight: u16 = 0;
        loop {
            match text.get(at) {
                Some(',') => {
                    at += 1;
                    break;
                }
                None => {
                    read.push((weight << WEIGHT_SHIFT) | position);
                    return Some((read, at));
                }
                Some(c) if C_SPACE.contains(c) => {
                    read.push((weight << WEIGHT_SHIFT) | position);
                    return Some((read, at));
                }
                Some(c) if c.is_ascii_digit() => at += 1,
                Some(c) => {
                    let letter = match c.to_ascii_uppercase() {
                        'A' | '*' => 3,
                        'B' => 2,
                        'C' => 1,
                        'D' => 0,
                        _ => return None,
                    };
                    if weight != 0 {
                        return None;
                    }
                    weight = letter;
                    at += 1;
                }
            }
        }
        read.push((weight << WEIGHT_SHIFT) | position);
    }
}

/// Positions as `uniquePos` keeps them: ascending, one per position with its highest weight, at most 256, and none after the largest position.
fn unique_positions(mut all: Vec<u16>) -> Vec<u16> {
    let position = |q: &u16| q & MAX_POSITION;
    all.sort_by_key(position);
    let mut kept: Vec<u16> = Vec::new();
    for q in all {
        match kept.last_mut() {
            Some(last) if position(last) == position(&q) => *last = (*last).max(q),
            _ => {
                if kept.len() == MAX_POSITIONS
                    || kept
                        .last()
                        .is_some_and(|last| position(last) == MAX_POSITION)
                {
                    break;
                }
                kept.push(q);
            }
        }
    }
    kept
}

/// A tsvector read as `tsvectorin` reads it: its lexemes sorted and merged, `None` for a syntax or size error.
fn read_tsvector(value: &str) -> Option<Vec<(String, Vec<u16>)>> {
    let text: Vec<char> = value.chars().collect();
    let mut at = 0;
    let mut read: Vec<(String, Vec<u16>)> = Vec::new();
    loop {
        while text.get(at).is_some_and(|c| C_SPACE.contains(c)) {
            at += 1;
        }
        if at == text.len() {
            break;
        }
        let (word, end) = lexeme(&text, at, false)?;
        at = end;
        let mut found: Vec<u16> = Vec::new();
        if text.get(at) == Some(&':') {
            (found, at) = positions(&text, at + 1)?;
        }
        read.push((word, found));
    }
    read.sort_by(|a, b| a.0.cmp(&b.0));
    let mut merged: Vec<(String, Vec<u16>)> = Vec::new();
    for (word, found) in read {
        match merged.last_mut() {
            Some((last, all)) if *last == word => all.extend(found),
            _ => merged.push((word, found)),
        }
    }
    Some(
        merged
            .into_iter()
            .map(|(word, all)| (word, unique_positions(all)))
            .collect(),
    )
}

/// A tsquery read as `tsqueryin` reads it: its nodes in postfix order, or the error PostgreSQL raises as a value; `None` for a syntax or size error.
fn read_tsquery(value: &str) -> Option<Read<Vec<QueryNode>>> {
    let text: Vec<char> = value.chars().collect();
    let mut parser = QueryParser {
        text,
        at: 0,
        open: 0,
        wait: Wait::FirstOperand,
        nodes: Vec::new(),
    };
    match parser.expression()? {
        Ok(()) => Some(Read::Value(parser.nodes)),
        Err(message) => Some(Read::Rejected(message)),
    }
}

/// What `gettoken_query_standard` waits for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wait {
    FirstOperand,
    Operand,
    Operator,
}

/// `makepol` and `gettoken_query_standard` over a tsquery's text.
struct QueryParser {
    text: Vec<char>,
    at: usize,
    open: usize,
    wait: Wait,
    nodes: Vec<QueryNode>,
}

/// A token of tsquery text.
enum Token {
    Operand(QueryNode),
    Operator(QueryNode),
    Open,
    Close,
    End,
}

impl QueryParser {
    /// One level of `makepol`, to its closing parenthesis or the end: `Some(Err)` for a value error, `None` for a syntax error.
    fn expression(&mut self) -> Option<Result<(), String>> {
        let mut stack: Vec<QueryNode> = Vec::new();
        loop {
            match self.token()? {
                Ok(Token::Operand(node)) => self.nodes.push(node),
                Ok(Token::Operator(node)) => {
                    let priority = node_priority(&node);
                    while let Some(top) = stack.last() {
                        let holds = match node {
                            QueryNode::Not => priority >= node_priority(top),
                            _ => priority > node_priority(top),
                        };
                        if holds {
                            break;
                        }
                        self.nodes.extend(stack.pop());
                    }
                    if stack.len() == MAX_OPERATORS {
                        return None;
                    }
                    stack.push(node);
                }
                Ok(Token::Open) => {
                    if let Err(message) = self.expression()? {
                        return Some(Err(message));
                    }
                }
                Ok(Token::Close | Token::End) => {
                    self.nodes.extend(stack.drain(..).rev());
                    return Some(Ok(()));
                }
                Err(message) => return Some(Err(message)),
            }
        }
    }

    /// The next token, as `gettoken_query_standard` reads it: `Some(Err)` for a value error, `None` for a syntax error.
    fn token(&mut self) -> Option<Result<Token, String>> {
        while self.text.get(self.at).is_some_and(|c| C_SPACE.contains(c)) {
            self.at += 1;
        }
        let token = match (self.wait, self.text.get(self.at).copied()) {
            (Wait::FirstOperand | Wait::Operand, Some('!')) => {
                self.at += 1;
                self.wait = Wait::Operand;
                Token::Operator(QueryNode::Not)
            }
            (Wait::FirstOperand | Wait::Operand, Some('(')) => {
                self.at += 1;
                self.open += 1;
                if self.open > MAX_NESTING {
                    return None;
                }
                self.wait = Wait::Operand;
                Token::Open
            }
            (Wait::FirstOperand, None) => Token::End,
            (Wait::FirstOperand | Wait::Operand, Some(':') | None) => return None,
            (Wait::FirstOperand | Wait::Operand, Some(_)) => {
                let (word, end) = lexeme(&self.text, self.at, true)?;
                self.at = end;
                let (weights, prefix) = self.modifiers();
                self.wait = Wait::Operator;
                Token::Operand(QueryNode::Operand {
                    word,
                    weights,
                    prefix,
                })
            }
            (Wait::Operator, Some('&')) => {
                self.at += 1;
                self.wait = Wait::Operand;
                Token::Operator(QueryNode::And)
            }
            (Wait::Operator, Some('|')) => {
                self.at += 1;
                self.wait = Wait::Operand;
                Token::Operator(QueryNode::Or)
            }
            (Wait::Operator, Some('<')) => match self.phrase()? {
                Ok(distance) => {
                    self.wait = Wait::Operand;
                    Token::Operator(QueryNode::Phrase(distance))
                }
                Err(message) => return Some(Err(message)),
            },
            (Wait::Operator, Some(')')) => {
                self.at += 1;
                self.open = self.open.checked_sub(1)?;
                Token::Close
            }
            (Wait::Operator, None) if self.open == 0 => Token::End,
            (Wait::Operator, _) => return None,
        };
        Some(Ok(token))
    }

    /// The weights and prefix flag after an operand's colon, as `get_modifiers` reads them.
    fn modifiers(&mut self) -> (u8, bool) {
        let (mut weights, mut prefix) = (0, false);
        if self.text.get(self.at) != Some(&':') {
            return (weights, prefix);
        }
        self.at += 1;
        while let Some(c) = self.text.get(self.at) {
            match c {
                'a' | 'A' => weights |= 8,
                'b' | 'B' => weights |= 4,
                'c' | 'C' => weights |= 2,
                'd' | 'D' => weights |= 1,
                '*' => prefix = true,
                _ => break,
            }
            self.at += 1;
        }
        (weights, prefix)
    }

    /// A phrase operator from its `<`, as `parse_phrase_operator` reads it: its distance, the error past the largest, or `None` where it reads none, which `gettoken_query_standard` takes as a syntax error.
    fn phrase(&mut self) -> Option<Result<u16, String>> {
        let mut at = self.at + 1;
        let distance = match self.text.get(at)? {
            '-' => {
                at += 1;
                1
            }
            c if c.is_ascii_digit() => {
                let rest = self.text.get(at..)?;
                let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
                let number: String = rest.iter().take(digits).collect();
                at += digits;
                match number.parse::<u16>() {
                    Ok(distance) if distance <= MAX_DISTANCE => distance,
                    _ => return Some(Err(DISTANCE_ERROR.to_owned())),
                }
            }
            _ => return None,
        };
        if self.text.get(at) != Some(&'>') || at + 1 == self.text.len() {
            return None;
        }
        self.at = at + 1;
        Some(Ok(distance))
    }
}

/// A node's priority in `tsearch_op_priority`, a lexeme's above them all.
fn node_priority(node: &QueryNode) -> u8 {
    match node {
        QueryNode::Operand { .. } => OPERAND_PRIORITY,
        QueryNode::Not => NOT_PRIORITY,
        QueryNode::Phrase(_) => PHRASE_PRIORITY,
        QueryNode::And => AND_PRIORITY,
        QueryNode::Or => OR_PRIORITY,
    }
}

/// A lexeme as `infix` quotes it, with its modifiers.
fn operand_text(word: &str, weights: u8, prefix: bool) -> String {
    let mut text = format!("'{}'", word.replace('\\', "\\\\").replace('\'', "''"));
    if weights != 0 || prefix {
        text.push(':');
        if prefix {
            text.push('*');
        }
        for (bit, letter) in [(8, 'A'), (4, 'B'), (2, 'C'), (1, 'D')] {
            if weights & bit != 0 {
                text.push(letter);
            }
        }
    }
    text
}

/// `text` in parentheses where `wrap`, as `infix` writes an operand of lower priority.
fn wrapped(text: &str, wrap: bool) -> String {
    match wrap {
        true => format!("( {text} )"),
        false => text.to_owned(),
    }
}

/// An operator's text between its operands.
fn operator_text(node: &QueryNode) -> String {
    match node {
        QueryNode::And => " & ".to_owned(),
        QueryNode::Or => " | ".to_owned(),
        QueryNode::Phrase(1) => " <-> ".to_owned(),
        QueryNode::Phrase(distance) => format!(" <{distance}> "),
        QueryNode::Not | QueryNode::Operand { .. } => String::new(),
    }
}

/// A query's text as `infix` writes it and its top priority; with `drop_not`, as `tsquerytree` writes it after `clean_NOT`, `None` where nothing is left.
fn query_text(nodes: &[QueryNode], drop_not: bool) -> Option<(String, u8)> {
    let mut stack: Vec<Option<(String, u8)>> = Vec::new();
    for node in nodes {
        let entry = match node {
            QueryNode::Operand {
                word,
                weights,
                prefix,
            } => Some((operand_text(word, *weights, *prefix), OPERAND_PRIORITY)),
            QueryNode::Not => match (stack.pop()?, drop_not) {
                (_, true) | (None, false) => None,
                (Some((text, priority)), false) => Some((
                    format!("!{}", wrapped(&text, priority < NOT_PRIORITY)),
                    NOT_PRIORITY,
                )),
            },
            _ => {
                let right = stack.pop()?;
                let left = stack.pop()?;
                let priority = node_priority(node);
                match (left, right) {
                    (Some((l, lp)), Some((r, rp))) => {
                        let wrap_right = rp < priority
                            || matches!(node, QueryNode::Phrase(_)) && rp == PHRASE_PRIORITY;
                        Some((
                            format!(
                                "{}{}{}",
                                wrapped(&l, lp < priority),
                                operator_text(node),
                                wrapped(&r, wrap_right)
                            ),
                            priority,
                        ))
                    }
                    _ if *node == QueryNode::Or => None,
                    (Some(one), None) | (None, Some(one)) => Some(one),
                    (None, None) => None,
                }
            }
        };
        stack.push(entry);
    }
    stack.pop().flatten()
}

/// A tsvector constant.
fn vector_sql(lexemes: &[(String, Vec<u16>)]) -> String {
    let items: Vec<String> = lexemes
        .iter()
        .map(|(word, found)| {
            let found: Vec<String> = found.iter().map(u16::to_string).collect();
            format!("({}, [{}])", quoted_text(word), found.join(", "))
        })
        .collect();
    format!("CAST([{}] AS {TS_VECTOR})", items.join(", "))
}

/// A tsquery constant.
fn query_sql(nodes: &[QueryNode]) -> String {
    let (text, priority) = query_text(nodes, false).unwrap_or((String::new(), OPERAND_PRIORITY));
    let items: Vec<String> = nodes.iter().map(node_sql).collect();
    format!(
        "CAST({{'t': {}, 'r': {priority}, 'q': [{}]}} AS {TS_QUERY})",
        quoted_text(&text),
        items.join(", ")
    )
}

/// A query node as a row of `TS_QUERY`'s nodes.
fn node_sql(node: &QueryNode) -> String {
    match node {
        QueryNode::Operand {
            word,
            weights,
            prefix,
        } => format!("(0, 0, {}, {weights}, {prefix})", quoted_text(word)),
        QueryNode::Not => "(1, 0, NULL, 0, false)".to_owned(),
        QueryNode::And => "(2, 0, NULL, 0, false)".to_owned(),
        QueryNode::Or => "(3, 0, NULL, 0, false)".to_owned(),
        QueryNode::Phrase(distance) => format!("(4, {distance}, NULL, 0, false)"),
    }
}

/// A tsvector or tsquery constant read from `value` as its input function reads it; `None` for another type, or where PostgreSQL raises a syntax or size error, which the caller refuses.
pub(crate) fn tsearch_literal(value: &str, to: PostgresType) -> Option<Emitted> {
    match to {
        PostgresType::TsVector => {
            let lexemes = read_tsvector(value)?;
            Some(Emitted {
                sql: vector_sql(&lexemes),
                data_type: to,
                literal: Some(Literal::Lexemes(lexemes)),
            })
        }
        PostgresType::TsQuery => Some(match read_tsquery(value)? {
            Read::Value(nodes) => query_literal(nodes),
            Read::Rejected(message) => typed(
                format!("CAST(error({}) AS {TS_QUERY})", rejected(&message)),
                to,
            ),
        }),
        _ => None,
    }
}

/// A tsquery constant of `nodes`.
fn query_literal(nodes: Vec<QueryNode>) -> Emitted {
    Emitted {
        sql: query_sql(&nodes),
        data_type: PostgresType::TsQuery,
        literal: Some(Literal::Query(nodes)),
    }
}

/// `body` over `value`, bound once by a lambda where its SQL is more than a column or a constant.
fn bound(value: &Emitted, name: &str, body: impl FnOnce(&str) -> String) -> String {
    if plain(&value.sql) || value.literal.is_some() {
        return body(&value.sql);
    }
    format!(
        "list_transform([{}], lambda {name}: {})[1]",
        value.sql,
        body(name)
    )
}

/// The constant nodes of a tsquery constant.
fn nodes_of(value: &Emitted) -> Option<&Vec<QueryNode>> {
    match &value.literal {
        Some(Literal::Query(nodes)) => Some(nodes),
        _ => None,
    }
}

/// The SQL of each value that is not a constant being NULL, `None` where every value is one.
fn any_null(values: &[&str]) -> Option<String> {
    let checks: Vec<String> = values.iter().map(|v| format!("{v} IS NULL")).collect();
    (!checks.is_empty()).then(|| checks.join(" OR "))
}

/// A tsvector's text as `tsvectorout` writes it.
fn vector_text(v: &str) -> String {
    format!(
        "array_to_string(list_transform({v}, lambda ts_e: '''' || replace(replace(ts_e['l'], '\\', '\\\\'), '''', '''''') || '''' \
         || if(len(ts_e['p']) = 0, '', ':' || array_to_string(list_transform(ts_e['p'], lambda ts_q: \
         CAST(ts_q & {MAX_POSITION} AS VARCHAR) || ['', 'C', 'B', 'A'][(ts_q >> {WEIGHT_SHIFT}) + 1]), ','))), ' ')"
    )
}

/// A constant lexeme as `tsvectorout` writes it, with its positions and weights.
fn lexeme_text(word: &str, found: &[u16]) -> String {
    let text = operand_text(word, 0, false);
    if found.is_empty() {
        return text;
    }
    let found: Vec<String> = found
        .iter()
        .map(|q| {
            let weight = ["", "C", "B", "A"]
                .get(usize::from(q >> WEIGHT_SHIFT))
                .copied()
                .unwrap_or_default();
            format!("{}{weight}", q & MAX_POSITION)
        })
        .collect();
    format!("{text}:{}", found.join(","))
}

/// `value`'s text as PostgreSQL writes its type, folded for a constant; `None` for other types.
pub(crate) fn tsearch_text(value: &Emitted) -> Option<String> {
    Some(match (&value.literal, value.data_type) {
        (Some(Literal::Query(nodes)), PostgresType::TsQuery) => quoted_text(
            &query_text(nodes, false)
                .map(|(text, _)| text)
                .unwrap_or_default(),
        ),
        (_, PostgresType::TsQuery) => format!("{}['t']", value.sql),
        (Some(Literal::Lexemes(lexemes)), PostgresType::TsVector) => {
            let items: Vec<String> = lexemes
                .iter()
                .map(|(word, found)| lexeme_text(word, found))
                .collect();
            quoted_text(&items.join(" "))
        }
        (_, PostgresType::TsVector) => bound(value, "ts_v", vector_text),
        _ => return None,
    })
}

/// A query side's text as an operator over it writes it, in parentheses where its priority is below `below` or, for a phrase's right side, equal to a phrase's; folded for a constant.
fn side_text(value: &Emitted, s: &str, below: u8, right_of_phrase: bool) -> String {
    if let Some(nodes) = nodes_of(value) {
        let (text, priority) = query_text(nodes, false).unwrap_or_default();
        let wrap = priority < below || right_of_phrase && priority == PHRASE_PRIORITY;
        return quoted_text(&wrapped(&text, wrap));
    }
    let condition = match right_of_phrase {
        true => format!("{s}['r'] <= {PHRASE_PRIORITY}"),
        false => format!("{s}['r'] < {below}"),
    };
    format!("CASE WHEN {condition} THEN '( ' || {s}['t'] || ' )' ELSE {s}['t'] END")
}

/// `!!a`, `a && b`, `a || b` or a phrase of two queries, as tsquery_op.c builds them: an empty side gives the other, an empty query under `!!` stays empty; folded where both are constants.
fn combined(node: QueryNode, a: &Emitted, b: Option<&Emitted>) -> Emitted {
    match (nodes_of(a), b.map(nodes_of)) {
        (Some(x), None) if x.is_empty() => return query_literal(Vec::new()),
        (Some(x), None) => return query_literal([x.clone(), vec![node]].concat()),
        (Some(x), Some(Some(y))) => {
            return query_literal(match (x.is_empty(), y.is_empty()) {
                (true, _) => y.clone(),
                (_, true) => x.clone(),
                _ => [x.clone(), y.clone(), vec![node]].concat(),
            });
        }
        _ => {}
    }
    let priority = node_priority(&node);
    let sql = bound(a, "ts_a", |sa| match b {
        None => format!(
            "CASE WHEN len({sa}['q']) = 0 THEN {sa} ELSE CAST({{'t': '!' || {}, 'r': {priority}, 'q': list_append({sa}['q'], {})}} AS {TS_QUERY}) END",
            side_text(a, sa, NOT_PRIORITY, false),
            node_sql(&node)
        ),
        Some(b) => bound(b, "ts_b", |sb| {
            let phrase = matches!(node, QueryNode::Phrase(_));
            let built = format!(
                "CAST({{'t': {} || '{}' || {}, 'r': {priority}, 'q': list_concat({sa}['q'], {sb}['q'], [{}])}} AS {TS_QUERY})",
                side_text(a, sa, priority, false),
                operator_text(&node),
                side_text(b, sb, priority, phrase),
                node_sql(&node)
            );
            let mut whens: Vec<String> = Vec::new();
            let nulls: Vec<&str> = [(a, sa), (b, sb)]
                .iter()
                .filter(|(value, _)| value.literal.is_none())
                .map(|(_, s)| *s)
                .collect();
            if let Some(null) = any_null(&nulls) {
                whens.push(format!("WHEN {null} THEN NULL"));
            }
            for (value, s, other) in [(a, sa, sb), (b, sb, sa)] {
                match nodes_of(value) {
                    Some(nodes) if nodes.is_empty() => return other.to_owned(),
                    Some(_) => {}
                    None => whens.push(format!("WHEN len({s}['q']) = 0 THEN {other}")),
                }
            }
            format!("CASE {} ELSE {built} END", whens.join(" "))
        }),
    });
    typed(sql, PostgresType::TsQuery)
}

/// `v @@ q` of a constant query without a phrase, as plain boolean SQL over the vector: each lexeme is present, as a prefix of one, or with a position of its weights; `None` for a query with a phrase.
fn plain_match(v: &str, nodes: &[QueryNode]) -> Option<String> {
    let mut stack: Vec<String> = Vec::new();
    for node in nodes {
        let entry = match node {
            QueryNode::Operand {
                word,
                weights,
                prefix,
            } => {
                let w = quoted_text(word);
                let same = match prefix {
                    true => format!("starts_with(ts_e['l'], {w})"),
                    false => format!("ts_e['l'] = {w}"),
                };
                match (weights, prefix) {
                    (0, false) => {
                        format!("list_contains(list_transform({v}, lambda ts_e: ts_e['l']), {w})")
                    }
                    (0, true) => format!("len(list_filter({v}, lambda ts_e: {same})) > 0"),
                    _ => format!(
                        "len(list_filter({v}, lambda ts_e: {same} AND (len(ts_e['p']) = 0 OR \
                         len(list_filter(ts_e['p'], lambda ts_q: {weights} & (1 << (ts_q >> {WEIGHT_SHIFT})) > 0)) > 0))) > 0"
                    ),
                }
            }
            QueryNode::Not => format!("(NOT {})", stack.pop()?),
            QueryNode::And | QueryNode::Or => {
                let right = stack.pop()?;
                let left = stack.pop()?;
                let verb = match node {
                    QueryNode::And => "AND",
                    _ => "OR",
                };
                format!("({left} {verb} {right})")
            }
            QueryNode::Phrase(_) => return None,
        };
        stack.push(entry);
    }
    stack.pop()
}

/// `v @@ q` as `TS_execute` evaluates it, over a stack `list_reduce` folds: each entry is the boolean match and, for phrases, `TS_phrase_execute`'s outcome `m` (0 no, 1 yes, 2 maybe, which `@@` reads as no), its positions `p`, whether they are negated `n` and its width `w`.
fn general_match(v: &str, q: &str) -> String {
    let found = format!(
        "list_filter({v}, lambda ts_e: ts_e['l'] = ts_n['l'] OR ts_n['x'] AND starts_with(ts_e['l'], ts_n['l']))"
    );
    let weighed = format!("ts_n['w'] = 0 OR ts_n['w'] & (1 << (ts_q >> {WEIGHT_SHIFT})) > 0");
    let operand = format!(
        "list_transform([{found}], lambda ts_h: list_transform([list_sort(list_distinct(flatten(list_transform(ts_h, lambda ts_e: \
         list_transform(list_filter(ts_e['p'], lambda ts_q: {weighed}), lambda ts_q: CAST(ts_q & {MAX_POSITION} AS INTEGER))))))], \
         lambda ts_hp: {{'b': len(list_filter(ts_h, lambda ts_e: len(ts_e['p']) = 0 OR len(list_filter(ts_e['p'], lambda ts_q: {weighed})) > 0)) > 0, \
         'm': CASE WHEN len(list_filter(ts_h, lambda ts_e: len(ts_e['p']) = 0)) > 0 THEN 2 WHEN len(ts_hp) > 0 THEN 1 ELSE 0 END, \
         'p': ts_hp, 'n': false, 'w': 0}})[1])[1]"
    );
    let not = "{'b': NOT ts_c['b'], 'm': CASE ts_c['m'] WHEN 0 THEN 1 WHEN 2 THEN 2 ELSE CAST(len(ts_c['p']) > 0 AS TINYINT) END, \
               'p': ts_c['p'], 'n': CASE ts_c['m'] WHEN 0 THEN true WHEN 1 THEN len(ts_c['p']) > 0 AND NOT ts_c['n'] ELSE ts_c['n'] END, \
               'w': ts_c['w']}";
    let out = |p: &str, negated: bool| format!("{{'p': {p}, 'n': {negated}}}");
    let union = "list_sort(list_distinct(list_concat(ts_l, ts_r)))";
    let both = "list_filter(ts_l, lambda ts_y: list_contains(ts_r, ts_y))";
    let left_only = "list_filter(ts_l, lambda ts_y: NOT list_contains(ts_r, ts_y))";
    let right_only = "list_filter(ts_r, lambda ts_y: NOT list_contains(ts_l, ts_y))";
    let and_phrase = format!(
        "CASE WHEN ts_a['n'] AND ts_c['n'] THEN {} WHEN ts_a['n'] THEN {} WHEN ts_c['n'] THEN {} ELSE {} END",
        out(union, true),
        out(right_only, false),
        out(left_only, false),
        out(both, false)
    );
    let or = format!(
        "CASE WHEN ts_a['n'] AND ts_c['n'] THEN {} WHEN ts_a['n'] THEN {} WHEN ts_c['n'] THEN {} ELSE {} END",
        out(both, true),
        out(left_only, true),
        out(right_only, true),
        out(union, false)
    );
    let width = "CASE ts_n['k'] WHEN 4 THEN ts_n['d'] + ts_a['w'] + ts_c['w'] \
                 WHEN 3 THEN greatest(if(ts_a['m'] = 0, 0, ts_a['w']), if(ts_c['m'] = 0, 0, ts_c['w'])) \
                 ELSE greatest(ts_a['w'], ts_c['w']) END";
    let left_offset = "CASE ts_n['k'] WHEN 4 THEN ts_n['d'] + ts_c['w'] ELSE ts_ww - if(ts_n['k'] = 3 AND ts_a['m'] = 0, 0, ts_a['w']) END";
    let right_offset = "CASE ts_n['k'] WHEN 4 THEN 0 ELSE ts_ww - if(ts_n['k'] = 3 AND ts_c['m'] = 0, 0, ts_c['w']) END";
    let positioned = format!(
        "list_transform([{width}], lambda ts_ww: list_transform([list_transform(ts_a['p'], lambda ts_y: ts_y + {left_offset})], lambda ts_l: \
         list_transform([list_transform(ts_c['p'], lambda ts_y: ts_y + {right_offset})], lambda ts_r: \
         list_transform([CASE WHEN ts_n['k'] = 3 THEN {or} ELSE {and_phrase} END], lambda ts_o: \
         {{'m': CASE WHEN ts_o['n'] OR len(ts_o['p']) > 0 THEN 1 ELSE 0 END, 'p': ts_o['p'], 'n': ts_o['n'], 'w': ts_ww}})[1])[1])[1])[1]"
    );
    let phrase = format!(
        "CASE WHEN ts_n['k'] <> 3 AND (ts_a['m'] = 0 OR ts_c['m'] = 0) OR ts_n['k'] = 3 AND ts_a['m'] = 0 AND ts_c['m'] = 0 \
         THEN {{'m': 0, 'p': [], 'n': false, 'w': 0}} WHEN ts_a['m'] = 2 OR ts_c['m'] = 2 THEN {{'m': 2, 'p': [], 'n': false, 'w': 0}} \
         ELSE {positioned} END"
    );
    let binary = format!(
        "list_transform([{phrase}], lambda ts_f: {{'b': CASE ts_n['k'] WHEN 2 THEN ts_a['b'] AND ts_c['b'] WHEN 3 THEN ts_a['b'] OR ts_c['b'] \
         ELSE ts_f['m'] = 1 END, 'm': ts_f['m'], 'p': ts_f['p'], 'n': ts_f['n'], 'w': ts_f['w']}})[1]"
    );
    format!(
        "list_reduce({q}, lambda ts_s, ts_n: CASE WHEN ts_n['k'] = 0 THEN list_append(ts_s, {operand}) \
         WHEN ts_n['k'] = 1 THEN list_transform([ts_s[-1]], lambda ts_c: list_append(ts_s[:-2], {not}))[1] \
         ELSE list_transform([ts_s[-2]], lambda ts_a: list_transform([ts_s[-1]], lambda ts_c: list_append(ts_s[:-3], {binary}))[1])[1] END, \
         CAST([] AS STRUCT(b BOOLEAN, m TINYINT, p INTEGER[], n BOOLEAN, w INTEGER)[]))[1]['b']"
    )
}

/// `v @@ q`: false for an empty query, plain boolean SQL for a constant one without a phrase, else `general_match`; NULL where either is.
fn matched(v: &Emitted, q: &Emitted) -> String {
    bound(v, "ts_v", |sv| {
        if let Some(nodes) = nodes_of(q) {
            return match plain_match(sv, nodes) {
                Some(sql) => sql,
                None if !nodes.is_empty() => general_match(sv, &format!("{}['q']", q.sql)),
                None if v.literal.is_some() => "false".to_owned(),
                None => format!("CASE WHEN {sv} IS NOT NULL THEN false END"),
            };
        }
        bound(q, "ts_q0", |sq| {
            let nulls: Vec<&str> = [(v, sv), (q, sq)]
                .iter()
                .filter(|(value, _)| value.literal.is_none())
                .map(|(_, s)| *s)
                .collect();
            let guard = any_null(&nulls).unwrap_or_else(|| "false".to_owned());
            format!(
                "CASE WHEN {guard} THEN NULL ELSE coalesce({}, false) END",
                general_match(sv, &format!("{sq}['q']"))
            )
        })
    })
}

/// The lexemes of a query, a constant list for a constant one.
fn query_lexemes(value: &Emitted) -> String {
    match nodes_of(value) {
        Some(nodes) => {
            let words: Vec<String> = nodes
                .iter()
                .filter_map(|node| match node {
                    QueryNode::Operand { word, .. } => Some(quoted_text(word)),
                    _ => None,
                })
                .collect();
            format!("CAST([{}] AS VARCHAR[])", words.join(", "))
        }
        None => format!(
            "list_transform(list_filter({}['q'], lambda ts_n: ts_n['k'] = 0), lambda ts_n: ts_n['l'])",
            value.sql
        ),
    }
}

/// A weight letter as `parse_weight` reads it, as its weight bits; `None` for another.
fn weight(letter: &str) -> Option<u16> {
    match letter {
        "a" | "A" => Some(3),
        "b" | "B" => Some(2),
        "c" | "C" => Some(1),
        "d" | "D" => Some(0),
        _ => None,
    }
}

/// `value` as `to` where a text search argument goes: one already, or a string constant read as one; `None` for anything else.
fn argument(value: &Emitted, to: PostgresType) -> Option<Emitted> {
    match (&value.literal, value.data_type) {
        (_, from) if from == to => Some(value.clone()),
        (Some(Literal::Text(text)), PostgresType::Text) => tsearch_literal(text, to),
        _ => None,
    }
}

/// Whether `value` is text PostgreSQL does not read as the other operand's type: a typed text value, not an untyped string constant.
fn loose_text(value: &Emitted) -> bool {
    matches!(value.data_type, PostgresType::Text | PostgresType::Varchar)
        && !matches!(value.literal, Some(Literal::Text(_)))
}

/// An operator or function on text search values, `None` where neither the name nor an argument is one, so the caller's rules apply.
pub(crate) fn tsearch(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let ours = |value: &Emitted| {
        matches!(
            value.data_type,
            PostgresType::TsVector | PostgresType::TsQuery
        )
    };
    if !TEXT_SEARCH_FUNCTIONS.contains(&name) && !args.iter().any(ours) {
        return None;
    }
    let _rule = site.log.rule(TEXT_SEARCH_RULE);
    Some(converted(name, args))
}

/// The conversion of a text search operator or function.
fn converted(name: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    use PostgresType::{TsQuery, TsVector};
    let outside = || {
        let types: Vec<String> = args.iter().map(|value| value.data_type.name()).collect();
        outside_function(
            name,
            format!("PostgreSQL has no {name} of {}", types.join(", ")),
        )
    };
    let refused = |reason: &str| refused_function(name, reason.to_owned());
    if args
        .iter()
        .any(|value| value.data_type == PostgresType::Null)
    {
        return Err(refused(&format!("no rule converts {name} of a bare NULL")));
    }
    let as_vector = |value: &Emitted| argument(value, TsVector).ok_or_else(outside);
    let as_query = |value: &Emitted| argument(value, TsQuery).ok_or_else(outside);
    let vector_sql = |value: &Emitted, body: &dyn Fn(&str) -> String| {
        typed(
            format!("CAST({} AS {TS_VECTOR})", bound(value, "ts_v", body)),
            TsVector,
        )
    };
    let is = |value: &Emitted, to: PostgresType| value.data_type == to;
    Ok(match (name, args) {
        ("@@", [a, b]) if is(a, TsVector) => {
            typed(matched(a, &as_query(b)?), PostgresType::Boolean)
        }
        ("@@", [a, b]) if is(a, TsQuery) && !is(b, PostgresType::Text) => {
            typed(matched(&as_vector(b)?, a), PostgresType::Boolean)
        }
        ("@@", _) => {
            return Err(refused_syntax(
                TEXT_SEARCH_MATCH_SYNTAX,
                "no rule converts @@ of text, which PostgreSQL reads through a text search configuration".to_owned(),
            ));
        }
        ("||", [a, b]) if [a, b].iter().any(|value| loose_text(value)) => {
            let piece = |value: &Emitted| tsearch_text(value).unwrap_or_else(|| value.sql.clone());
            typed(
                format!("({} || {})", piece(a), piece(b)),
                PostgresType::Text,
            )
        }
        ("||", [a, b]) if is(a, TsVector) || is(b, TsVector) => {
            concatenated(&as_vector(a)?, &as_vector(b)?)
        }
        ("||" | "&&", [a, b]) => combined(
            match name {
                "||" => QueryNode::Or,
                _ => QueryNode::And,
            },
            &as_query(a)?,
            Some(&as_query(b)?),
        ),
        ("<->", [a, b]) => combined(QueryNode::Phrase(1), &as_query(a)?, Some(&as_query(b)?)),
        ("tsquery_phrase", [a, b]) => {
            combined(QueryNode::Phrase(1), &as_query(a)?, Some(&as_query(b)?))
        }
        ("tsquery_phrase", [a, b, distance]) => match &distance.literal {
            Some(Literal::Number(digits)) => match digits.parse::<u16>() {
                Ok(d) if d <= MAX_DISTANCE => {
                    combined(QueryNode::Phrase(d), &as_query(a)?, Some(&as_query(b)?))
                }
                _ => typed(
                    format!("CAST(error({}) AS {TS_QUERY})", rejected(DISTANCE_ERROR)),
                    TsQuery,
                ),
            },
            _ => {
                return Err(refused(
                    "no rule converts tsquery_phrase of a distance that is not a constant",
                ));
            }
        },
        ("!!", [a]) => combined(QueryNode::Not, &as_query(a)?, None),
        ("@>" | "<@", [a, b]) => {
            let (a, b) = (as_query(a)?, as_query(b)?);
            let (outer, inner) = match name {
                "@>" => (&a, &b),
                _ => (&b, &a),
            };
            typed(
                format!(
                    "list_has_all({}, {})",
                    query_lexemes(outer),
                    query_lexemes(inner)
                ),
                PostgresType::Boolean,
            )
        }
        ("numnode", [a]) => {
            let a = as_query(a)?;
            match nodes_of(&a) {
                Some(nodes) => typed(nodes.len().to_string(), PostgresType::Integer),
                None => typed(
                    format!("CAST(len({}['q']) AS INTEGER)", a.sql),
                    PostgresType::Integer,
                ),
            }
        }
        ("querytree", [a]) => {
            let a = as_query(a)?;
            let sql = match nodes_of(&a) {
                Some(nodes) if nodes.is_empty() => quoted_text(""),
                Some(nodes) => quoted_text(
                    &query_text(nodes, true).map_or_else(|| "T".to_owned(), |(text, _)| text),
                ),
                None => bound(&a, "ts_q0", |q| {
                    format!(
                        "CASE WHEN {q} IS NOT NULL THEN {} END",
                        written(&format!("{q}['q']"), true)
                    )
                }),
            };
            typed(sql, PostgresType::Text)
        }
        ("length", [a]) if is(a, TsVector) => typed(
            format!("CAST(len({}) AS INTEGER)", a.sql),
            PostgresType::Integer,
        ),
        ("strip", [a]) => vector_sql(&as_vector(a)?, &|v| {
            format!("list_transform({v}, lambda ts_e: (ts_e['l'], []))")
        }),
        ("setweight", [a, letter, rest @ ..]) if rest.len() <= 1 => {
            let a = as_vector(a)?;
            let bits = match (&letter.literal, letter.data_type) {
                (Some(Literal::Text(letter)), _) => {
                    match weight(&letter.chars().take(1).collect::<String>()) {
                        Some(bits) => (bits << WEIGHT_SHIFT).to_string(),
                        None => {
                            return Ok(typed(
                                format!(
                                    "CAST(error({}) AS {TS_VECTOR})",
                                    rejected(&format!("unrecognized weight: \"{letter}\""))
                                ),
                                TsVector,
                            ));
                        }
                    }
                }
                (_, PostgresType::Char) => {
                    let message = format!(
                        "'{ARGUMENT_REJECTED}: unrecognized weight: \"' || {w} || '\"'",
                        w = letter.sql
                    );
                    format!(
                        "CASE {w} WHEN 'A' THEN 49152 WHEN 'a' THEN 49152 WHEN 'B' THEN 32768 WHEN 'b' THEN 32768 \
                         WHEN 'C' THEN 16384 WHEN 'c' THEN 16384 WHEN 'D' THEN 0 WHEN 'd' THEN 0 \
                         ELSE CAST(error({message}) AS INTEGER) END",
                        w = letter.sql
                    )
                }
                _ => return Err(outside()),
            };
            let set = format!(
                "list_transform(ts_e['p'], lambda ts_q: CAST(ts_q & {MAX_POSITION} | {bits} AS USMALLINT))"
            );
            let weighted = match rest {
                [] => vector_sql(&a, &|v| {
                    format!("list_transform({v}, lambda ts_e: (ts_e['l'], {set}))")
                }),
                [words] if matches!(words.data_type, PostgresType::TextArray) => {
                    vector_sql(&a, &|v| {
                        format!(
                            "list_transform({v}, lambda ts_e: (ts_e['l'], if(list_contains({}, ts_e['l']), {set}, ts_e['p'])))",
                            words.sql
                        )
                    })
                }
                _ => return Err(outside()),
            };
            match letter.literal {
                Some(_) => weighted,
                None => typed(
                    format!(
                        "CASE WHEN {} IS NOT NULL THEN {} END",
                        letter.sql, weighted.sql
                    ),
                    TsVector,
                ),
            }
        }
        ("ts_delete", [a, words]) => {
            let a = as_vector(a)?;
            let keep = match words.data_type {
                PostgresType::Text => format!("ts_e['l'] IS DISTINCT FROM {}", words.sql),
                PostgresType::TextArray => {
                    format!(
                        "NOT coalesce(list_contains({}, ts_e['l']), false)",
                        words.sql
                    )
                }
                _ => return Err(outside()),
            };
            let deleted = vector_sql(&a, &|v| format!("list_filter({v}, lambda ts_e: {keep})"));
            match words.literal {
                Some(_) => deleted,
                None => typed(
                    format!(
                        "CASE WHEN {} IS NOT NULL THEN {} END",
                        words.sql, deleted.sql
                    ),
                    TsVector,
                ),
            }
        }
        ("tsvector_to_array", [a]) => {
            let a = as_vector(a)?;
            typed(
                format!("list_transform({}, lambda ts_e: ts_e['l'])", a.sql),
                PostgresType::TextArray,
            )
        }
        ("array_to_tsvector", [words]) if words.data_type == PostgresType::TextArray => typed(
            bound(words, "ts_w", |w| {
                format!(
                    "CASE WHEN list_count({w}) < len({w}) THEN CAST(error({}) AS {TS_VECTOR}) \
                     WHEN list_contains({w}, '') THEN CAST(error({}) AS {TS_VECTOR}) \
                     WHEN len(list_filter({w}, lambda ts_x: strlen(ts_x) > {MAX_LEXEME_BYTES})) > 0 THEN CAST(error({}) AS {TS_VECTOR}) \
                     ELSE CAST(list_transform(list_sort(list_distinct({w})), lambda ts_x: (ts_x, [])) AS {TS_VECTOR}) END",
                    rejected("lexeme array may not contain nulls"),
                    rejected("lexeme array may not contain empty strings"),
                    rejected("word is too long")
                )
            }),
            TsVector,
        ),
        ("ts_filter", [a, letters]) => {
            let a = as_vector(a)?;
            let Some(Literal::Text(letters)) = &letters.literal else {
                return Err(refused(
                    "no rule converts ts_filter of weights that are not a constant",
                ));
            };
            let Some(body) = letters
                .strip_prefix('{')
                .and_then(|rest| rest.strip_suffix('}'))
            else {
                return Err(refused("no rule reads this \"char\"[] constant"));
            };
            let mut mask = 0_u16;
            for letter in body.split(',') {
                let Some(bits) = weight(letter) else {
                    return Err(refused("no rule reads this \"char\"[] constant"));
                };
                mask |= 1 << bits;
            }
            vector_sql(&a, &|v| {
                format!(
                    "list_filter(list_transform({v}, lambda ts_e: (ts_e['l'], list_filter(ts_e['p'], \
                     lambda ts_q: {mask} & (1 << (ts_q >> {WEIGHT_SHIFT})) > 0))), lambda ts_e: len(ts_e[2]) > 0)"
                )
            })
        }
        ("ts_rewrite", _) => {
            return Err(refused(
                "no rule rewrites a tsquery as ts_rewrite matches and sorts its subtrees",
            ));
        }
        _ => return Err(outside()),
    })
}

/// `a || b` of two vectors as `tsvector_concat` builds it: every lexeme of both in order, `b`'s positions moved past `a`'s last, and a lexeme's positions cut after 256 or the largest position.
fn concatenated(a: &Emitted, b: &Emitted) -> Emitted {
    let sql = bound(a, "ts_va", |va| {
        bound(b, "ts_vb", |vb| {
            let shift = format!(
                "coalesce(list_max(flatten(list_transform({va}, lambda ts_e: list_transform(ts_e['p'], lambda ts_q: ts_q & {MAX_POSITION})))), 0)"
            );
            let positions = |v: &str| {
                format!("coalesce(list_filter({v}, lambda ts_e: ts_e['l'] = ts_w)[1]['p'], [])")
            };
            let nulls: Vec<&str> = [(a, va), (b, vb)]
                .iter()
                .filter(|(value, _)| value.literal.is_none())
                .map(|(_, v)| *v)
                .collect();
            let body = format!(
                "list_transform([{shift}], lambda ts_m: list_transform(list_sort(list_distinct(list_concat(list_transform({va}, lambda ts_e: ts_e['l']), \
                 list_transform({vb}, lambda ts_e: ts_e['l'])))), lambda ts_w: list_transform([list_concat({}, list_transform({}, lambda ts_q: \
                 CAST(ts_q >> {WEIGHT_SHIFT} << {WEIGHT_SHIFT} | least((ts_q & {MAX_POSITION}) + ts_m, {MAX_POSITION}) AS USMALLINT)))], \
                 lambda ts_c: (ts_w, ts_c[:least({MAX_POSITIONS}, coalesce(list_position(list_transform(ts_c, lambda ts_q: ts_q & {MAX_POSITION}), {MAX_POSITION}), len(ts_c)))]))[1]))[1]",
                positions(va),
                positions(vb)
            );
            match any_null(&nulls) {
                Some(null) => format!("CASE WHEN {null} THEN NULL ELSE {body} END"),
                None => body,
            }
        })
    });
    typed(
        format!("CAST({sql} AS {TS_VECTOR})"),
        PostgresType::TsVector,
    )
}

/// The rows of `unnest(tsvector)`: each lexeme as `record_out` writes `(lexeme, positions, weights)`, NULL positions and weights for a lexeme without any; `None` for another call.
pub(crate) fn tsearch_set(
    name: &str,
    args: &[Emitted],
    element: &str,
) -> Option<(String, Emitted)> {
    let [vector] = args else { return None };
    if name != UNNEST || vector.data_type != PostgresType::TsVector {
        return None;
    }
    let positions = format!(
        "'{{' || array_to_string(list_transform({element}['p'], lambda ts_q: ts_q & {MAX_POSITION}), ',') || '}}'"
    );
    let weights = format!(
        "'{{' || array_to_string(list_transform({element}['p'], lambda ts_q: ['D', 'C', 'B', 'A'][(ts_q >> {WEIGHT_SHIFT}) + 1]), ',') || '}}'"
    );
    let record = format!(
        "'(' || {} || ',' || if(len({element}['p']) = 0, ',', {} || ',' || {}) || ')'",
        record_field(&format!("{element}['l']")),
        record_field(&positions),
        record_field(&weights)
    );
    Some((
        format!("unnest({})", vector.sql),
        typed(record, PostgresType::Record),
    ))
}

/// A query's text from its nodes `q`, folded by `list_reduce` over a stack of each node's text and priority. With `drop_not`, as `querytree` writes it: a `!` and an `|` over it leave nothing, which an `&` or phrase above drops, and nothing left reads `T`.
fn written(q: &str, drop_not: bool) -> String {
    let wrap = |entry: &str, condition: &str| {
        format!("CASE WHEN {condition} THEN '( ' || {entry}['t'] || ' )' ELSE {entry}['t'] END")
    };
    let priority = "[4, 2, 1, 3][ts_n['k']]";
    let operator = "CASE ts_n['k'] WHEN 2 THEN ' & ' WHEN 3 THEN ' | ' ELSE if(ts_n['d'] = 1, ' <-> ', ' <' || ts_n['d'] || '> ') END";
    let leaf = "'''' || replace(replace(ts_n['l'], '\\', '\\\\'), '''', '''''') || '''' || if(ts_n['w'] > 0 OR ts_n['x'], ':' \
                || if(ts_n['x'], '*', '') || if(ts_n['w'] & 8 > 0, 'A', '') || if(ts_n['w'] & 4 > 0, 'B', '') \
                || if(ts_n['w'] & 2 > 0, 'C', '') || if(ts_n['w'] & 1 > 0, 'D', ''), '')";
    let joined = format!(
        "{{'t': {} || {operator} || {}, 'r': {priority}}}",
        wrap("ts_s[-2]", &format!("ts_s[-2]['r'] < {priority}")),
        wrap(
            "ts_s[-1]",
            &format!("ts_s[-1]['r'] < {priority} OR ts_n['k'] = 4 AND ts_s[-1]['r'] = 3")
        )
    );
    let (not, binary) = match drop_not {
        false => (
            format!(
                "{{'t': '!' || {}, 'r': 4}}",
                wrap("ts_s[-1]", "ts_s[-1]['r'] < 4")
            ),
            joined,
        ),
        true => (
            "NULL".to_owned(),
            format!(
                "CASE WHEN ts_n['k'] = 3 AND (ts_s[-2] IS NULL OR ts_s[-1] IS NULL) OR ts_s[-2] IS NULL AND ts_s[-1] IS NULL THEN NULL \
                 WHEN ts_s[-2] IS NULL THEN ts_s[-1] WHEN ts_s[-1] IS NULL THEN ts_s[-2] ELSE {joined} END"
            ),
        ),
    };
    let reduced = format!(
        "list_reduce({q}, lambda ts_s, ts_n: CASE ts_n['k'] WHEN 0 THEN list_append(ts_s, {{'t': {leaf}, 'r': 5}}) \
         WHEN 1 THEN list_append(ts_s[:-2], {not}) ELSE list_append(ts_s[:-3], {binary}) END, \
         CAST([] AS STRUCT(t VARCHAR, r UTINYINT)[]))[1]"
    );
    match drop_not {
        false => format!("coalesce({reduced}['t'], '')"),
        true => format!("if(len({q}) = 0, '', coalesce({reduced}['t'], 'T'))"),
    }
}

/// A matched lexeme `w`, unquoted and unescaped as `gettoken_tsvector` reads it.
fn unescaped(w: &str) -> String {
    format!(
        r"CASE WHEN starts_with({w}, '''') THEN regexp_replace({w}[2:-2], '\\(.)|''('')', '\1\2', 'g') ELSE regexp_replace({w}, '\\(.)', '\1', 'g') END"
    )
}

/// `body` over the text `x`, bound once by a lambda where it is more than a column.
fn over_text(x: &str, body: impl FnOnce(&str) -> String) -> String {
    match plain(x) {
        true => body(x),
        false => format!("list_transform([{x}], lambda ts_x: {})[1]", body("ts_x")),
    }
}

/// Whether text, apart from what `token` matches, is only white space.
fn only_tokens(x: &str, token: &str) -> String {
    format!(
        "regexp_full_match(regexp_replace({x}, {}, '', 'g'), {})",
        quoted_text(token),
        quoted_text(&format!("{SPACE_CLASS}*"))
    )
}

/// Text cast to tsvector or tsquery at run time, as `tsvectorin` and `tsqueryin` read it; text whose reading no rule shows raises.
pub(crate) fn read_tsearch_text(x: &str, to: PostgresType) -> Option<Emitted> {
    let sql = match to {
        PostgresType::TsVector => over_text(x, read_vector_text),
        PostgresType::TsQuery => over_text(x, read_query_text),
        _ => return None,
    };
    Some(typed(sql, to))
}

/// Text read as a tsvector: each lexeme with its positions, sorted and merged as `uniqueentry` and `uniquePos` keep them.
fn read_vector_text(x: &str) -> String {
    let token = format!("(?:{QUOTED_LEXEME}|{VECTOR_WORD})(?::{VECTOR_POSITIONS})?");
    let whole = format!("^{SPACE_CLASS}*(?:{token}(?:{SPACE_CLASS}+|$))*$");
    let parts = format!("^({QUOTED_LEXEME}|{VECTOR_WORD})(?::({VECTOR_POSITIONS}))?$");
    let unread = format!(
        "CAST(error({}) AS {TS_VECTOR})",
        quoted_text(UNREAD_TSVECTOR_ERROR)
    );
    let position = format!(
        "CAST(CASE upper(regexp_extract(ts_s, '([A-Da-d*])[0-9]*$', 1)) WHEN 'A' THEN 49152 WHEN '*' THEN 49152 WHEN 'B' THEN 32768 WHEN 'C' THEN 16384 ELSE 0 END \
         | least(CAST(regexp_extract(ts_s, '^[0-9]+') AS INTEGER), {MAX_POSITION}) AS USMALLINT)"
    );
    let lexemes = format!(
        "list_transform(regexp_extract_all({x}, {token}), lambda ts_t: list_transform([regexp_extract(ts_t, {parts}, ['w', 'p'])], \
         lambda ts_m: {{'l': {word}, 'p': if(ts_m['p'] = '', CAST([] AS USMALLINT[]), \
         list_transform(string_split(ts_m['p'], ','), lambda ts_s: {position}))}})[1])",
        token = quoted_text(&token),
        parts = quoted_text(&parts),
        word = unescaped("ts_m['w']")
    );
    let all = "flatten(list_transform(list_filter(ts_lx, lambda ts_e: ts_e['l'] = ts_w), lambda ts_e: ts_e['p']))";
    let unique = format!(
        "list_transform([list_transform(list_sort(list_distinct(list_transform({all}, lambda ts_q: ts_q & {MAX_POSITION}))), \
         lambda ts_pp: list_max(list_filter({all}, lambda ts_q: ts_q & {MAX_POSITION} = ts_pp)))], \
         lambda ts_u: ts_u[:least({MAX_POSITIONS}, coalesce(list_position(list_transform(ts_u, lambda ts_q: ts_q & {MAX_POSITION}), {MAX_POSITION}), len(ts_u)))])[1]"
    );
    let merged = format!(
        "list_transform(list_sort(list_distinct(list_transform(ts_lx, lambda ts_e: ts_e['l']))), lambda ts_w: {{'l': ts_w, 'p': {unique}}})"
    );
    format!(
        "CASE WHEN {x} IS NULL THEN NULL WHEN NOT regexp_full_match({x}, {whole}) OR NOT {spaces} THEN {unread} \
         ELSE CAST(list_transform([{lexemes}], lambda ts_lx: CASE WHEN len(list_filter(ts_lx, lambda ts_e: ts_e['l'] = '' \
         OR strlen(ts_e['l']) > {MAX_LEXEME_BYTES} OR list_contains(list_transform(ts_e['p'], lambda ts_q: ts_q & {MAX_POSITION}), 0))) > 0 \
         THEN {unread} ELSE {merged} END)[1] AS {TS_VECTOR}) END",
        whole = quoted_text(&whole),
        spaces = only_tokens(x, &token)
    )
}

/// Text read as a tsquery: its tokens folded by `makepol`'s operator stack into postfix nodes, kept with the text `infix` writes of them.
fn read_query_text(x: &str) -> String {
    let token =
        format!(r"!|\(|\)|&|\||<(?:-|[0-9]+)>|(?:{QUOTED_LEXEME}|{QUERY_WORD})(?::[ABCDabcd*]*)?");
    let parts = format!("^({QUOTED_LEXEME}|{QUERY_WORD})(?::([ABCDabcd*]*))?$");
    let has = |letter: &str| format!("CAST(contains(upper(ts_m['m']), '{letter}') AS INTEGER)");
    let operand = format!(
        "list_transform([regexp_extract(ts_t, {parts}, ['w', 'm'])], lambda ts_m: (0, 0, {word}, \
         {a} * 8 + {b} * 4 + {c} * 2 + {d}, contains(ts_m['m'], '*')))[1]",
        parts = quoted_text(&parts),
        word = unescaped("ts_m['w']"),
        a = has("A"),
        b = has("B"),
        c = has("C"),
        d = has("D")
    );
    let tokens = format!(
        "list_transform(regexp_extract_all({x}, {token}), lambda ts_t: CAST(CASE ts_t WHEN '!' THEN (1, 0, NULL, 0, false) \
         WHEN '&' THEN (2, 0, NULL, 0, false) WHEN '|' THEN (3, 0, NULL, 0, false) WHEN '(' THEN (5, 0, NULL, 0, false) \
         WHEN ')' THEN (6, 0, NULL, 0, false) WHEN '<->' THEN (4, 1, NULL, 0, false) \
         ELSE CASE WHEN starts_with(ts_t, '<') THEN (4, coalesce(TRY_CAST(ts_t[2:-2] AS INTEGER), {past}), NULL, 0, false) \
         ELSE {operand} END END AS {READ_NODE}))",
        token = quoted_text(&token),
        past = u32::from(MAX_DISTANCE) + 1
    );
    let priority = "[4, 2, 1, 3, 0]";
    let paren =
        "list_position(list_transform(list_reverse(ts_p['s']), lambda ts_o: ts_o['k'] = 5), true)";
    let popped = format!(
        "coalesce(list_position(list_transform(list_reverse(ts_p['s']), lambda ts_o: {priority}[ts_o['k']] < {priority}[ts_n['k']]), true) - 1, len(ts_p['s']))"
    );
    let step = format!(
        "CASE WHEN ts_n['k'] IN (0, 1, 5) AND ts_p['e'] OR ts_n['k'] IN (2, 3, 4, 6) AND NOT ts_p['e'] OR ts_n['k'] = 6 AND {paren} IS NULL \
         OR ts_n['k'] = 0 AND (ts_n['l'] = '' OR strlen(ts_n['l']) > {MAX_LEXEME_BYTES}) OR len(ts_p['s']) >= {MAX_OPERATORS} \
         THEN {{'o': ts_p['o'], 's': ts_p['s'], 'e': ts_p['e'], 'b': true}} \
         WHEN ts_n['k'] = 0 THEN {{'o': list_append(ts_p['o'], ts_n), 's': ts_p['s'], 'e': true, 'b': ts_p['b']}} \
         WHEN ts_n['k'] IN (1, 5) THEN {{'o': ts_p['o'], 's': list_append(ts_p['s'], ts_n), 'e': false, 'b': ts_p['b']}} \
         WHEN ts_n['k'] = 6 THEN list_transform([{paren} - 1], lambda ts_c: {{'o': list_concat(ts_p['o'], list_reverse(ts_p['s'])[1:ts_c]), \
         's': ts_p['s'][1:len(ts_p['s']) - ts_c - 1], 'e': true, 'b': ts_p['b']}})[1] \
         ELSE list_transform([{popped}], lambda ts_c: {{'o': list_concat(ts_p['o'], list_reverse(ts_p['s'])[1:ts_c]), \
         's': list_append(ts_p['s'][1:len(ts_p['s']) - ts_c], ts_n), 'e': false, 'b': ts_p['b']}})[1] END"
    );
    let folded = format!(
        "list_reduce(list_prepend(NULL, ts_tk), lambda ts_p, ts_n: CASE WHEN ts_n IS NULL THEN ts_p ELSE {step} END, \
         CAST({{'o': [], 's': [], 'e': false, 'b': false}} AS STRUCT(o {READ_NODE}[], s {READ_NODE}[], e BOOLEAN, b BOOLEAN)))"
    );
    let raise = |message: &str| format!("CAST(error({message}) AS {TS_QUERY})");
    format!(
        "CASE WHEN {x} IS NULL THEN NULL WHEN NOT {spaces} THEN {unread} ELSE list_transform([{tokens}], lambda ts_tk: \
         list_transform([{folded}], lambda ts_f: CASE WHEN len(ts_tk) = 0 THEN CAST({{'t': '', 'r': {OPERAND_PRIORITY}, 'q': []}} AS {TS_QUERY}) \
         WHEN ts_f['b'] OR NOT ts_f['e'] OR list_contains(list_transform(ts_f['s'], lambda ts_o: ts_o['k']), 5) THEN {unread} \
         WHEN len(list_filter(ts_tk, lambda ts_o: ts_o['k'] = 4 AND ts_o['d'] > {MAX_DISTANCE})) > 0 THEN {distance} \
         ELSE list_transform([CAST(list_concat(ts_f['o'], list_reverse(ts_f['s'])) AS {QUERY_NODE}[])], lambda ts_qn: \
         CAST({{'t': {text}, 'r': if(ts_qn[-1]['k'] = 0, {OPERAND_PRIORITY}, [4, 2, 1, 3][ts_qn[-1]['k']]), 'q': ts_qn}} AS {TS_QUERY}))[1] END)[1])[1] END",
        spaces = only_tokens(x, &token),
        unread = raise(&quoted_text(UNREAD_TSQUERY_ERROR)),
        distance = raise(&rejected(DISTANCE_ERROR)),
        text = written("ts_qn", false)
    )
}
