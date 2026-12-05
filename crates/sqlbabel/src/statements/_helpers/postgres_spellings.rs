//! PostgreSQL: the spelling keys of a statement's tokens, read with its own scanner, telling apart forms the shared tree reads as one.

use std::collections::BTreeSet;

use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_evidence::cases::models::CaseInput;
use sqlbabel_parse::postgres::scan::main::scan::scan;
use sqlbabel_parse::postgres::scan::models::{Token, TokenKind};
use sqlbabel_semantics::postgres::profile::main::postgres_operator_resolves::postgres_operator_resolves;

use crate::statements::constants::{
    CALL_KEY_VALUE, CALL_ORDERED, CALL_SIMILAR, CALL_WITHIN_GROUP, SPELLING,
};

/// The operators PostgreSQL names itself, as written, and their spelling keys.
const OPERATORS: &[(&str, &str)] = &[
    ("&", "op_amp"),
    ("|", "op_bar"),
    ("#", "op_hash"),
    ("~", "op_tilde"),
    ("~*", "op_tilde_star"),
    ("!~", "op_bang_tilde"),
    ("!~*", "op_bang_tilde_star"),
    ("^@", "op_caret_at"),
    ("<<", "op_lt_lt"),
    (">>", "op_gt_gt"),
    ("^", "op_caret"),
    ("@", "op_at"),
    ("|/", "op_bar_slash"),
    ("||/", "op_bar_bar_slash"),
    ("||", "op_bar_bar"),
    ("&&", "op_amp_amp"),
    ("@>", "op_at_gt"),
    ("<@", "op_lt_at"),
    ("->", "op_minus_gt"),
    ("->>", "op_minus_gt_gt"),
    ("#>", "op_hash_gt"),
    ("#>>", "op_hash_gt_gt"),
    ("#-", "op_hash_minus"),
    ("?", "op_qmark"),
    ("?|", "op_qmark_bar"),
    ("?&", "op_qmark_amp"),
    ("@?", "op_at_qmark"),
    ("@@", "op_at_at"),
];

/// The comparison operators a row compares with, as written.
const COMPARISONS: &[&str] = &["=", "<>", "!=", "<", "<=", ">", ">="];

/// Words after which `ALL` quantifies a set operation or a select list, not a comparison with a subquery.
const SET_QUANTIFIER_WORDS: &[&str] = &["union", "intersect", "except", "select"];

/// Words before `( SELECT` that make it something other than a scalar subquery.
const QUERY_OPENERS: &[&str] = &[
    "in",
    "any",
    "some",
    "all",
    "exists",
    "array",
    "from",
    "join",
    "lateral",
    "as",
    "union",
    "intersect",
    "except",
    "materialized",
];

/// Words a row's parenthesis may follow without being a call's: clause and logic keywords.
const ROW_LEADERS: &[&str] = &[
    "select", "where", "and", "or", "not", "on", "when", "then", "else", "having", "case", "by",
];

/// Words a type name starts with, as the scanner folds them; a string after one is a typed literal.
const TYPE_WORDS: &[&str] = &[
    "bigint",
    "bit",
    "bool",
    "boolean",
    "bytea",
    "char",
    "character",
    "date",
    "dec",
    "decimal",
    "double",
    "float",
    "float4",
    "float8",
    "inet",
    "int",
    "int2",
    "int4",
    "int8",
    "integer",
    "interval",
    "json",
    "jsonb",
    "money",
    "nchar",
    "numeric",
    "real",
    "smallint",
    "text",
    "time",
    "timestamp",
    "timestamptz",
    "timetz",
    "uuid",
    "varbit",
    "varchar",
    "zone",
];

/// The calls PostgreSQL writes with keywords between their arguments, and those keywords.
const KEYWORD_CALLS: &[(&str, &[(&str, &str)])] = &[
    ("overlay", &[("placing", "overlay_placing")]),
    ("position", &[("in", "position_in")]),
    ("trim", &[("from", "trim_from")]),
    (
        "substring",
        &[
            ("from", "substring_from"),
            ("for", "substring_for"),
            ("similar", "substring_similar"),
        ],
    ),
];

/// The prefix of a Unicode-escaped string or identifier, `U&`, read in any case.
const UNICODE_PREFIX: &str = "u&";

/// The `<>` spelling of not-equals, beside `!=`.
const ANGLE_NOT_EQUALS: &str = "<>";

/// The words besides type words a type name before a typed string may hold, as `double precision` or `time with time zone`.
const TYPE_PHRASE_WORDS: &[&str] = &["precision", "with"];

/// The type word of an interval, as a string's type, a cast's target or a column's declared type starts.
const INTERVAL_WORD: &str = "interval";

/// The type words a typed date or time string is written after, `zone` ending `with time zone`.
const DATETIME_WORDS: &[&str] = &["date", "time", "timestamp", "timestamptz", "timetz", "zone"];

/// The fields an interval type may name after it, as `interval day to second`.
const INTERVAL_FIELDS: &[&str] = &["year", "month", "day", "hour", "minute", "second"];

/// The operand classes whose operators PostgreSQL documents apart from numeric and string ones, and those operators.
const TYPED_OPERATORS: &[(&str, &[&str])] = &[
    ("datetime", &["+", "-", "*", "/"]),
    ("json", &["||", "-", "@>", "<@", "@@"]),
    ("array", &["||", "@>", "<@"]),
    (
        "geometry",
        &[
            "+", "-", "*", "/", "#", "@-@", "@@", "##", "<->", "&&", "<<", ">>", "&<", "&>", "<<|",
            "|>>", "&<|", "|&>", "<^", ">^", "?#", "~=", "@>", "<@", "?-", "?|", "?-|", "?||",
        ],
    ),
    (
        "network",
        &["<<", "<<=", ">>", ">>=", "&&", "~", "&", "|", "+", "-"],
    ),
    (
        "range",
        &[
            "@>", "<@", "&&", "<<", ">>", "&<", "&>", "-|-", "+", "*", "-",
        ],
    ),
    ("textsearch", &["@@", "||", "&&", "<->", "@>", "<@"]),
];

/// The words after an operand that bind tighter than an arithmetic operator, so the operand ends later.
const TIGHTER_WORDS: &[&str] = &["at", "collate"];

/// The types PostgreSQL gives an integer literal within `int4`, one within `int8`, and a larger or numeric literal.
const INTEGER_TYPE: &str = "integer";
const BIGINT_TYPE: &str = "bigint";
const NUMERIC_TYPE: &str = "numeric";

/// The arithmetic operators PostgreSQL documents for numbers, keyed `numeric_<name>` between a number and a number or an untyped string literal.
const NUMERIC_OPERATORS: &[&str] = &["+", "-", "*", "/"];
/// The prefix operator PostgreSQL documents for numbers, `- <numeric_type>`, keyed `numeric_prefix_minus` before a number that is no literal: a minus before a number literal is part of the constant.
const NEGATION: &str = "-";

/// The first words of the number types.
const NUMBER_TYPE_WORDS: &[&str] = &[
    "smallint", "integer", "int", "int2", "int4", "int8", "bigint", "numeric", "decimal", "real",
    "float", "float4", "float8", "double",
];

/// The names of those operators in their syntax keys, `<class>_<name>`.
const OPERATOR_NAMES: &[(&str, &str)] = &[
    ("+", "plus"),
    ("-", "minus"),
    ("*", "star"),
    ("/", "slash"),
    ("||", "bar_bar"),
    ("@>", "at_gt"),
    ("<@", "lt_at"),
    ("@@", "at_at"),
    ("#", "hash"),
    ("@-@", "at_minus_at"),
    ("##", "hash_hash"),
    ("<->", "lt_minus_gt"),
    ("&&", "amp_amp"),
    ("<<", "lt_lt"),
    (">>", "gt_gt"),
    ("&<", "amp_lt"),
    ("&>", "amp_gt"),
    ("<<|", "lt_lt_bar"),
    ("|>>", "bar_gt_gt"),
    ("&<|", "amp_lt_bar"),
    ("|&>", "bar_amp_gt"),
    ("<^", "lt_caret"),
    (">^", "gt_caret"),
    ("?#", "qmark_hash"),
    ("~=", "tilde_eq"),
    ("?-", "qmark_minus"),
    ("?|", "qmark_bar"),
    ("?-|", "qmark_minus_bar"),
    ("?||", "qmark_bar_bar"),
    ("<<=", "lt_lt_eq"),
    (">>=", "gt_gt_eq"),
    ("~", "tilde"),
    ("&", "amp"),
    ("|", "bar"),
    ("-|-", "minus_bar_minus"),
];

/// The words that start or end a date, time or interval type name, as a column type, a cast target or a typed string writes it.
const DATETIME_TYPE_WORDS: &[&str] = &[
    "date",
    "interval",
    "time",
    "timestamp",
    "timestamptz",
    "timetz",
    "zone",
];

/// The words naming the JSON types.
const JSON_TYPE_WORDS: &[&str] = &["json", "jsonb"];

/// The geometric type words, as a column type, a cast target or a typed string writes them.
const GEOMETRY_TYPE_WORDS: &[&str] = &["point", "lseg", "line", "box", "path", "polygon", "circle"];

/// The network address type words.
const NETWORK_TYPE_WORDS: &[&str] = &["inet", "cidr", "macaddr", "macaddr8"];

/// The text search type words.
const TEXT_SEARCH_TYPE_WORDS: &[&str] = &["tsvector", "tsquery"];

/// The built-in range and multirange type words.
const RANGE_TYPE_WORDS: &[&str] = &[
    "int4range",
    "int8range",
    "numrange",
    "daterange",
    "tsrange",
    "tstzrange",
    "int4multirange",
    "int8multirange",
    "nummultirange",
    "datemultirange",
    "tsmultirange",
    "tstzmultirange",
];

/// PostgreSQL's general-purpose and statistical aggregates, whose plain calls the aggregate expression form writes.
const AGGREGATES: &[&str] = &[
    "any_value",
    "array_agg",
    "avg",
    "bit_and",
    "bit_or",
    "bit_xor",
    "bool_and",
    "bool_or",
    "corr",
    "count",
    "covar_pop",
    "covar_samp",
    "every",
    "json_agg",
    "json_agg_strict",
    "json_object_agg",
    "json_object_agg_strict",
    "json_object_agg_unique",
    "json_object_agg_unique_strict",
    "jsonb_agg",
    "jsonb_agg_strict",
    "jsonb_object_agg",
    "jsonb_object_agg_strict",
    "jsonb_object_agg_unique",
    "jsonb_object_agg_unique_strict",
    "max",
    "min",
    "range_agg",
    "range_intersect_agg",
    "regr_avgx",
    "regr_avgy",
    "regr_count",
    "regr_intercept",
    "regr_r2",
    "regr_slope",
    "regr_sxx",
    "regr_sxy",
    "regr_syy",
    "stddev",
    "stddev_pop",
    "stddev_samp",
    "string_agg",
    "sum",
    "var_pop",
    "var_samp",
    "variance",
    "xmlagg",
];

/// Words that end a join's own clause before any `ON` of it: another join or condition, or the query's next clause.
const JOIN_ENDS: &[&str] = &[
    "using",
    "join",
    "where",
    "group",
    "having",
    "window",
    "order",
    "limit",
    "offset",
    "fetch",
    "union",
    "intersect",
    "except",
];

/// Words that join a call's arguments in place of commas, as `substring(s FROM 1 FOR 2)` and `substring(s SIMILAR p ESCAPE e)` do.
const JOINING_WORDS: &[&str] = &["from", "for", "similar", "placing"];

/// Words that open a query standing as a call's argument, whose own FROM joins no arguments.
const QUERY_WORDS: &[&str] = &["select", "with", "values"];

/// Words after which `a.b` names a relation, a type, a collation or a target rather than a column.
const NOT_COLUMN_BEFORE: &[&str] = &[
    "from", "join", "only", "lateral", "table", "into", "update", "as", "column", "collate", "view",
];

/// The spelling keys of PostgreSQL `sql`: how its literals, numbers, comments, operators, keywords and cast targets are written, and its typed operators over `inputs`.
pub(crate) fn postgres_token_spellings(sql: &str, inputs: &[CaseInput]) -> BTreeSet<String> {
    let tokens: Vec<Token> = scan(sql)
        .into_iter()
        .filter(|token| !matches!(token.kind, TokenKind::Fault(_)))
        .collect();
    let mut keys: BTreeSet<&str> = BTreeSet::new();
    let mut previous_end = 0;
    for (position, token) in tokens.iter().enumerate() {
        let gap = sql.get(previous_end..token.start).unwrap_or_default();
        keys.extend(comments(gap));
        previous_end = token.end;
        let text = sql.get(token.start..token.end).unwrap_or_default();
        let next = tokens.get(position + 1);
        let before = position.checked_sub(1).and_then(|index| tokens.get(index));
        if let Some(key) = token_key(token, text) {
            keys.insert(key);
        }
        if let Some(key) = keyword_key(&tokens, position) {
            keys.insert(key);
        }
        if is_string(token) {
            if continued(text) {
                keys.insert("string_continuation");
            }
            let typed_by = before
                .and_then(word)
                .filter(|word| TYPE_WORDS.contains(word) && !zone_of_at(&tokens, position - 1));
            if typed_by.is_some() {
                keys.insert("type_string");
            }
            if typed_by.is_some_and(|word| DATETIME_WORDS.contains(&word)) {
                keys.insert("datetime_string");
            }
            if typed_by == Some("interval") {
                keys.insert("interval_string");
            }
            if next.is_some_and(|next| next.kind == TokenKind::Typecast) {
                keys.insert("string_cast");
            }
            let opened_by = |offset: usize| {
                position
                    .checked_sub(offset)
                    .and_then(|index| tokens.get(index))
            };
            if opened_by(1).is_some_and(|open| open.kind == TokenKind::Char('('))
                && let Some(call) = opened_by(2).and_then(word)
            {
                match call {
                    "cast" => {
                        keys.insert("cast_string");
                    }
                    name if TYPE_WORDS.contains(&name)
                        && next.is_some_and(|next| next.kind == TokenKind::Char(')')) =>
                    {
                        keys.insert("function_style_string");
                    }
                    _ => {}
                }
            }
        }
    }
    keys.extend(comments(sql.get(previous_end..).unwrap_or_default()));
    keys.extend(call_keywords(&tokens));
    keys.extend(call_shapes(&tokens));
    keys.extend(join_on(&tokens));
    keys.extend(query_commands(&tokens));
    keys.extend(qualified_column(&tokens));
    keys.extend(field_selection(&tokens));
    keys.extend(row_constructor(&tokens));
    if tokens
        .windows(2)
        .any(|pair| word(&pair[0]) == Some("operator") && pair[1].kind == TokenKind::Char('('))
    {
        keys.insert("operator_call");
    }
    keys.extend(argument_notations(&tokens));
    keys.extend(row_and_subquery_keys(&tokens, sql));
    keys.extend(overlaps_keys(&tokens, inputs));
    for start in type_starts(&tokens) {
        if let Some(key) = type_key(&tokens, start) {
            keys.insert(key);
        }
    }
    let mut spellings: BTreeSet<String> = keys
        .into_iter()
        .map(|key| format!("{SPELLING}{key}"))
        .collect();
    spellings.extend(typed_operators(&tokens, sql, inputs));
    spellings.extend(special_call_shapes(&tokens));
    spellings
}

/// The shape keys of calls whose documented forms differ by what stands in or after their parentheses: `call_within_group:` before `WITHIN GROUP`, else `call_ordered:` with `ORDER BY` among the arguments, `call_similar:` with `SIMILAR`, and `call_key_value:` with `VALUE` or `:` between a key and its value, each at the call's top level.
fn special_call_shapes(tokens: &[Token]) -> BTreeSet<String> {
    let mut keys: BTreeSet<String> = BTreeSet::new();
    for open in 1..tokens.len() {
        if tokens[open].kind != TokenKind::Char('(') {
            continue;
        }
        let (Some(name), Some(close)) = (word(&tokens[open - 1]), closing(tokens, open)) else {
            continue;
        };
        let name = name.to_ascii_uppercase();
        let within = tokens.get(close + 1).and_then(word) == Some("within")
            && tokens.get(close + 2).and_then(word) == Some("group");
        let top = top_level(tokens, open, close);
        let has_word = |wanted: &str| top.iter().any(|token| word(token) == Some(wanted));
        let ordered = top
            .windows(2)
            .any(|pair| word(pair[0]) == Some("order") && word(pair[1]) == Some("by"));
        let colon = top.iter().any(|token| token.kind == TokenKind::Char(':'));
        if within {
            keys.insert(format!("{CALL_WITHIN_GROUP}{name}"));
        } else if ordered {
            keys.insert(format!("{CALL_ORDERED}{name}"));
        }
        if has_word("similar") {
            keys.insert(format!("{CALL_SIMILAR}{name}"));
        }
        if has_word("value") || colon {
            keys.insert(format!("{CALL_KEY_VALUE}{name}"));
        }
    }
    keys
}

/// The upper-case names every call of which in PostgreSQL `sql` joins its arguments by words rather than commas: none of them is the comma-separated call form, so the statement keys no plain call of them.
pub(crate) fn word_joined_calls(sql: &str) -> BTreeSet<String> {
    let tokens: Vec<Token> = scan(sql)
        .into_iter()
        .filter(|token| !matches!(token.kind, TokenKind::Fault(_)))
        .collect();
    let (mut joined, mut plain): (BTreeSet<String>, BTreeSet<String>) = Default::default();
    for open in 1..tokens.len() {
        if tokens[open].kind != TokenKind::Char('(') {
            continue;
        }
        let (Some(name), Some(close)) = (word(&tokens[open - 1]), closing(tokens.as_slice(), open))
        else {
            continue;
        };
        let top = top_level(&tokens, open, close);
        let query = top
            .first()
            .and_then(|token| word(token))
            .is_some_and(|first| QUERY_WORDS.contains(&first));
        let by_words = !query
            && !top.iter().any(|token| token.kind == TokenKind::Char(','))
            && top
                .iter()
                .any(|token| word(token).is_some_and(|word| JOINING_WORDS.contains(&word)));
        match by_words {
            true => joined.insert(name.to_ascii_uppercase()),
            false => plain.insert(name.to_ascii_uppercase()),
        };
    }
    &joined - &plain
}

/// The tokens between the `(` at `open` and the `)` at `close` that no inner parenthesis or bracket holds.
fn top_level(tokens: &[Token], open: usize, close: usize) -> Vec<&Token> {
    let mut depth: usize = 0;
    let mut top: Vec<&Token> = Vec::new();
    for token in &tokens[open + 1..close] {
        match token.kind {
            TokenKind::Char('(' | '[') => depth += 1,
            TokenKind::Char(')' | ']') => depth = depth.saturating_sub(1),
            _ if depth == 0 => top.push(token),
            _ => {}
        }
    }
    top
}

/// The operand class of a type as a column, a cast or a typed string names it: an array, a JSON type, a geometric type, a network type, a built-in range or multirange type, a text search type, or a date, time or interval.
fn type_class(type_text: &str) -> Option<&'static str> {
    let lower = type_text.trim().to_ascii_lowercase();
    if lower.ends_with(']') {
        return Some("array");
    }
    let first = lower
        .split(|character: char| !character.is_ascii_alphanumeric())
        .next()
        .unwrap_or_default();
    match first {
        word if DATETIME_TYPE_WORDS.contains(&word) => Some("datetime"),
        word if JSON_TYPE_WORDS.contains(&word) => Some("json"),
        word if GEOMETRY_TYPE_WORDS.contains(&word) => Some("geometry"),
        word if NETWORK_TYPE_WORDS.contains(&word) => Some("network"),
        word if RANGE_TYPE_WORDS.contains(&word) => Some("range"),
        word if TEXT_SEARCH_TYPE_WORDS.contains(&word) => Some("textsearch"),
        _ => None,
    }
}

/// The syntax keys of the operators beside an operand of a class PostgreSQL documents them for apart: a column of its type, a cast to it or a string it types. A column cast, subscripted or qualified after its name is an operand of another type. The numeric operators key between a number and a number or an untyped string literal: PostgreSQL casts no text type to a number implicitly, so a text column or cast does not resolve to them.
fn typed_operators(tokens: &[Token], sql: &str, inputs: &[CaseInput]) -> BTreeSet<String> {
    let typed = |index: usize| tokens.get(index).and_then(word).and_then(type_class);
    let column = |index: usize| {
        let followed = tokens.get(index + 1).is_some_and(|next| {
            matches!(next.kind, TokenKind::Typecast | TokenKind::Char('[' | '.'))
        });
        if followed {
            return None;
        }
        let name = tokens.get(index).and_then(word)?;
        inputs
            .iter()
            .find(|input| input.column.name == name)
            .and_then(|input| type_class(&input.column.data_type))
    };
    let literal = |index: usize| {
        tokens
            .get(index)
            .filter(|token| is_string(token))
            .and_then(|_| index.checked_sub(1).and_then(typed))
    };
    let operand = |index: usize| {
        typed(index)
            .or_else(|| column(index))
            .or_else(|| literal(index))
    };
    let first_word = |type_text: &str| {
        let lower = type_text.trim().to_ascii_lowercase();
        let first = lower
            .split(|character: char| !character.is_ascii_alphanumeric())
            .next()
            .unwrap_or_default()
            .to_owned();
        (!lower.ends_with(']')).then_some(first)
    };
    let number = |type_word: &str| NUMBER_TYPE_WORDS.contains(&type_word).then_some(true);
    let number_or_text_operand = |index: usize| {
        let token = tokens.get(index)?;
        if matches!(token.kind, TokenKind::Integer | TokenKind::Numeric) {
            return Some(true);
        }
        if is_string(token) {
            return index
                .checked_sub(1)
                .and_then(|before| tokens.get(before))
                .and_then(word)
                .is_none_or(|before| !TYPE_WORDS.contains(&before))
                .then_some(false);
        }
        let name = word(token)?;
        if let Some(kind) = number(name) {
            return Some(kind);
        }
        if tokens
            .get(index + 1)
            .is_some_and(|next| next.kind == TokenKind::Typecast)
        {
            return tokens.get(index + 2).and_then(word).and_then(number);
        }
        let followed = tokens
            .get(index + 1)
            .is_some_and(|next| matches!(next.kind, TokenKind::Char('[' | '.')));
        let input = inputs.iter().find(|input| input.column.name == name)?;
        (!followed)
            .then(|| first_word(&input.column.data_type))
            .flatten()
            .and_then(|type_word| number(&type_word))
    };
    let mut keys: BTreeSet<String> = BTreeSet::new();
    for (position, token) in tokens.iter().enumerate() {
        let text = sql.get(token.start..token.end).unwrap_or_default();
        let Some((_, name)) = OPERATOR_NAMES.iter().find(|(spelled, _)| *spelled == text) else {
            continue;
        };
        let classes = [
            position.checked_sub(1).and_then(operand),
            operand(position + 1),
        ];
        let operands = [
            position.checked_sub(1).and_then(number_or_text_operand),
            number_or_text_operand(position + 1),
        ];
        let numeric = NUMERIC_OPERATORS.contains(&text)
            && classes.iter().all(Option::is_none)
            && operands.iter().all(Option::is_some)
            && operands.contains(&Some(true));
        let negation = text == NEGATION
            && opens_operand(tokens, position.checked_sub(1))
            && tokens
                .get(position + 1)
                .is_some_and(|next| !matches!(next.kind, TokenKind::Integer | TokenKind::Numeric))
            && number_or_text_operand(position + 1) == Some(true);
        let mut keyed = numeric || negation;
        if numeric {
            let key = format!("numeric_{name}");
            keys.insert(Construct::new(ConstructFamily::Syntax, key).key());
        }
        if negation {
            let key = format!("numeric_prefix_{name}");
            keys.insert(Construct::new(ConstructFamily::Syntax, key).key());
        }
        for class in classes.into_iter().flatten() {
            let documented = TYPED_OPERATORS
                .iter()
                .any(|(documented, operators)| *documented == class && operators.contains(&text));
            if documented {
                keyed = true;
                let key = format!("{class}_{name}");
                keys.insert(Construct::new(ConstructFamily::Syntax, key).key());
            }
        }
        if !keyed && let Some(key) = unresolved_operator(tokens, position, inputs, (text, name)) {
            keys.insert(Construct::new(ConstructFamily::Syntax, key).key());
        }
    }
    keys
}

/// Whether the token at `index`, or the statement's start without one, opens an operand: an operator after it is a prefix operator.
fn opens_operand(tokens: &[Token], index: Option<usize>) -> bool {
    match index.and_then(|index| tokens.get(index)) {
        None => true,
        Some(before) => {
            matches!(before.kind, TokenKind::Char('(' | ','))
                || word(before).is_some_and(|word| ROW_LEADERS.contains(&word))
        }
    }
}

/// `unresolved_<name>`, or `unresolved_prefix_<name>` for a prefix operator, when the operator at `position` stands between whole operands whose types PostgreSQL resolves no operator of that spelling for: a type error, which every form written that way documents the absence of. Only plain input columns, number literals and untyped string literals count as operands, and only where nothing that binds tighter reaches them.
fn unresolved_operator(
    tokens: &[Token],
    position: usize,
    inputs: &[CaseInput],
    (operator, name): (&str, &str),
) -> Option<String> {
    let token = |index: usize| tokens.get(index);
    let opens = |index: Option<usize>| opens_operand(tokens, index);
    let closes = |index: usize| match token(index) {
        None => true,
        Some(after) => {
            matches!(after.kind, TokenKind::Char(')' | ',' | ';'))
                || word(after).is_some_and(|word| !TIGHTER_WORDS.contains(&word))
        }
    };
    let operand = |index: usize| -> Option<Option<String>> {
        let operand = token(index)?;
        match operand.kind {
            TokenKind::Integer => {
                let literal_type =
                    match (operand.value.parse::<i32>(), operand.value.parse::<i64>()) {
                        (Ok(_), _) => INTEGER_TYPE,
                        (Err(_), Ok(_)) => BIGINT_TYPE,
                        (Err(_), Err(_)) => NUMERIC_TYPE,
                    };
                Some(Some(literal_type.to_owned()))
            }
            TokenKind::Numeric => Some(Some(NUMERIC_TYPE.to_owned())),
            _ if is_string(operand) => index
                .checked_sub(1)
                .and_then(token)
                .and_then(word)
                .is_none_or(|before| !TYPE_WORDS.contains(&before))
                .then_some(None),
            _ => {
                let name = word(operand)?;
                let followed = token(index + 1).is_some_and(|next| {
                    matches!(
                        next.kind,
                        TokenKind::Typecast | TokenKind::Char('[' | '.' | '(')
                    )
                });
                let input = inputs.iter().find(|input| input.column.name == name)?;
                (!followed).then(|| Some(input.column.data_type.clone()))
            }
        }
    };
    let prefix = opens(position.checked_sub(1));
    let (operands, key) = match prefix {
        true => (
            vec![operand(position + 1)?],
            format!("unresolved_prefix_{name}"),
        ),
        false => {
            let left = position.checked_sub(1)?;
            if !opens(left.checked_sub(1)) {
                return None;
            }
            (
                vec![operand(left)?, operand(position + 1)?],
                format!("unresolved_{name}"),
            )
        }
    };
    if !closes(position + 2) {
        return None;
    }
    let spelled: Vec<Option<&str>> = operands.iter().map(Option::as_deref).collect();
    (postgres_operator_resolves(operator, &spelled) == Some(false)).then_some(key)
}

/// The keys of the comments between two tokens: the scanner skips them, so their text is read from the gap.
fn comments(gap: &str) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = Vec::new();
    if gap.contains("/*") {
        keys.push("block_comment");
    }
    if gap.contains("--") {
        keys.push("line_comment");
    }
    keys
}

/// The key of a literal, number, identifier or operator token as written.
fn token_key(token: &Token, text: &str) -> Option<&'static str> {
    let unicode = text.len() > UNICODE_PREFIX.len()
        && text
            .get(..UNICODE_PREFIX.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(UNICODE_PREFIX));
    Some(match token.kind {
        TokenKind::String if unicode => "unicode_string",
        TokenKind::String => "quoted_string",
        TokenKind::EscapeString => "escape_string",
        TokenKind::DollarString => "dollar_string",
        TokenKind::BitString => "bit_string",
        TokenKind::HexString => "hex_string",
        TokenKind::QuotedIdent if unicode => "unicode_identifier",
        TokenKind::QuotedIdent => "quoted_identifier",
        TokenKind::Ident => "identifier",
        TokenKind::Integer | TokenKind::Numeric => number_key(text),
        TokenKind::NotEquals if text == ANGLE_NOT_EQUALS => "neq_angle",
        TokenKind::NotEquals => "neq_bang",
        TokenKind::Op | TokenKind::Char(_) => OPERATORS
            .iter()
            .find(|(spelled, _)| *spelled == text)
            .map(|(_, key)| *key)?,
        _ => return None,
    })
}

/// The key of a number as written: a radix prefix, digit separators, a point or an exponent.
fn number_key(text: &str) -> &'static str {
    let lower = text.to_ascii_lowercase();
    match lower.get(..2) {
        Some("0x") => return "hex_integer",
        Some("0o") => return "octal_integer",
        Some("0b") => return "binary_integer",
        _ => {}
    }
    match (
        lower.contains('_'),
        lower.contains('.'),
        lower.contains('e'),
    ) {
        (true, _, _) => "digit_separators",
        (false, true, _) if lower.starts_with('.') => "decimal_leading_point",
        (false, true, _) => "decimal",
        (false, false, true) => "exponent",
        (false, false, false) => "integer",
    }
}

/// The key of a keyword phrase starting at `position`, such as `IS NOT NULL` or `BETWEEN SYMMETRIC`.
fn keyword_key(tokens: &[Token], position: usize) -> Option<&'static str> {
    let at = |offset: usize| tokens.get(position + offset).and_then(word);
    let before = position
        .checked_sub(1)
        .and_then(|index| tokens.get(index))
        .and_then(word);
    Some(match at(0)? {
        "isnull" => "isnull",
        "notnull" => "notnull",
        "cast"
            if tokens
                .get(position + 1)
                .is_some_and(|next| next.kind == TokenKind::Char('(')) =>
        {
            "cast_keyword"
        }
        "is" => match (at(1)?, at(2)) {
            ("null", _) => "is_null",
            ("true", _) => "is_true",
            ("false", _) => "is_false",
            ("unknown", _) => "is_unknown",
            ("not", Some("null")) => "is_not_null",
            ("not", Some("true")) => "is_not_true",
            ("not", Some("false")) => "is_not_false",
            ("not", Some("unknown")) => "is_not_unknown",
            _ => return None,
        },
        "between" => match (before, at(1)) {
            (Some("not"), Some("symmetric")) => "not_between_symmetric",
            (Some("not"), _) => "not_between",
            (_, Some("symmetric")) => "between_symmetric",
            _ => "between",
        },
        "in" if tokens
            .get(position + 1)
            .is_some_and(|next| next.kind == TokenKind::Char('('))
            && !opens_query(tokens, position + 1) =>
        {
            match before {
                Some("not") => "not_in",
                _ => "in",
            }
        }
        "like" | "ilike" => match (at(0)?, before) {
            ("like", Some("not")) => "not_like",
            ("like", _) => "like",
            (_, Some("not")) => "not_ilike",
            _ => "ilike",
        },
        "similar" if at(1) == Some("to") => match before {
            Some("not") => "not_similar_to",
            _ => "similar_to",
        },
        "some" => "some",
        "json" | "json_scalar" | "json_serialize" | "json_array" | "json_object"
        | "json_exists" | "json_value" | "json_query" | "json_arrayagg" | "json_objectagg"
            if tokens
                .get(position + 1)
                .is_some_and(|next| next.kind == TokenKind::Char('('))
                && (at(0) != Some("json_object") || sql_json_object(tokens, position + 1)) =>
        {
            match at(0)? {
                "json" => "sql_json",
                "json_scalar" => "sql_json_scalar",
                "json_serialize" => "sql_json_serialize",
                "json_array" => "sql_json_array",
                "json_exists" => "sql_json_exists",
                "json_value" => "sql_json_value",
                "json_query" => "sql_json_query",
                "json_arrayagg" => "sql_json_arrayagg",
                "json_objectagg" => "sql_json_objectagg",
                _ => "sql_json_object",
            }
        }
        "trim"
            if tokens
                .get(position + 1)
                .is_some_and(|next| next.kind == TokenKind::Char('(')) =>
        {
            "trim_call"
        }
        "xmlconcat" | "xmlelement" | "xmlforest" | "xmlpi" | "xmlserialize" | "json_table"
            if tokens
                .get(position + 1)
                .is_some_and(|next| next.kind == TokenKind::Char('(')) =>
        {
            match at(0)? {
                "xmlconcat" => "sql_xmlconcat",
                "xmlelement" => "sql_xmlelement",
                "xmlforest" => "sql_xmlforest",
                "xmlpi" => "sql_xmlpi",
                "xmlserialize" => "sql_xmlserialize",
                _ => "sql_json_table",
            }
        }
        "merge_action"
            if tokens
                .get(position + 1)
                .is_some_and(|next| next.kind == TokenKind::Char('(')) =>
        {
            "merge_action"
        }
        _ => return None,
    })
}

/// The keys of keywords written between a call's arguments, such as the `PLACING` of `overlay`, tracking the word opening each parenthesis.
fn call_keywords(tokens: &[Token]) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = Vec::new();
    let mut openers: Vec<Option<&str>> = Vec::new();
    for (position, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::Char('(') => openers.push(
                position
                    .checked_sub(1)
                    .and_then(|index| tokens.get(index))
                    .and_then(word),
            ),
            TokenKind::Char(')') => {
                openers.pop();
            }
            _ => {
                let call = openers.last().copied().flatten();
                let spelled = KEYWORD_CALLS
                    .iter()
                    .find(|(name, _)| Some(*name) == call)
                    .and_then(|(_, words)| {
                        words
                            .iter()
                            .find(|(spelled, _)| Some(*spelled) == word(token))
                    });
                if let Some((_, key)) = spelled {
                    keys.push(key);
                }
            }
        }
    }
    keys
}

/// The folded word of a keyword or unquoted identifier token.
fn word(token: &Token) -> Option<&str> {
    match token.kind {
        TokenKind::Ident | TokenKind::Keyword(_) => Some(token.value.as_str()),
        _ => None,
    }
}

/// Whether a string token's text is quoted parts joined across a line break, as `'a'` then `'b'` on the next line.
fn continued(text: &str) -> bool {
    text.match_indices('\'').any(|(index, _)| {
        let rest = &text[index + 1..];
        let blank = rest.len() - rest.trim_start().len();
        rest[..blank].contains('\n') && rest[blank..].starts_with('\'')
    })
}

/// Whether the word at `position` is the `ZONE` of `AT TIME ZONE`, whose string names a zone rather than typing a literal.
fn zone_of_at(tokens: &[Token], position: usize) -> bool {
    let at = |back: usize| {
        position
            .checked_sub(back)
            .and_then(|index| tokens.get(index))
            .and_then(word)
    };
    at(0) == Some("zone") && at(1) == Some("time") && at(2) == Some("at")
}

/// The keys of the subquery and row forms PostgreSQL documents apart: `IN`, `ANY`, `SOME` and `ALL` over a subquery after a value or a row, a scalar subquery, and a row compared with a row or a subquery.
fn row_and_subquery_keys(tokens: &[Token], sql: &str) -> Vec<&'static str> {
    let comparison = |index: usize| {
        tokens
            .get(index)
            .and_then(|token| sql.get(token.start..token.end))
            .is_some_and(|text| COMPARISONS.contains(&text))
    };
    let row_before = |index: Option<usize>| index.is_some_and(|index| row_ends(tokens, index));
    let mut keys: Vec<&'static str> = Vec::new();
    for (position, token) in tokens.iter().enumerate() {
        let at = |offset: usize| tokens.get(position + offset).and_then(word);
        let before = position.checked_sub(1);
        match word(token) {
            Some(name @ ("in" | "any" | "some" | "all"))
                if opens_query(tokens, position + 1)
                    && !before
                        .and_then(|index| word(&tokens[index]))
                        .is_some_and(|word| SET_QUANTIFIER_WORDS.contains(&word)) =>
            {
                let is_in = matches!(name, "in");
                let negated = is_in && before.and_then(|index| word(&tokens[index])) == Some("not");
                let left = position.checked_sub(1 + usize::from(!is_in || negated));
                keys.push(match (name, negated, row_before(left)) {
                    ("in", false, false) => "in_query",
                    ("in", false, true) => "row_in_query",
                    ("in", true, false) => "not_in_query",
                    ("in", true, true) => "row_not_in_query",
                    ("any", _, false) => "any_query",
                    ("any", _, true) => "row_any_query",
                    ("some", _, false) => "some_query",
                    ("some", _, true) => "row_some_query",
                    (_, _, false) => "all_query",
                    (_, _, true) => "row_all_query",
                });
            }
            Some(name @ ("any" | "some" | "all"))
                if before.is_some_and(comparison) && !parenthesised_query(tokens, position + 1) =>
            {
                keys.push(match name {
                    "any" => "any_array",
                    "some" => "some_array",
                    _ => "all_array",
                });
            }
            Some("is") if row_before(before) => match (at(1), at(2)) {
                (Some("distinct"), _) => keys.push("row_distinct"),
                (Some("not"), Some("distinct")) => keys.push("row_not_distinct"),
                _ => {}
            },
            _ if comparison(position) && row_before(before) => {
                if opens_query(tokens, position + 1) {
                    keys.push("row_query_comparison");
                } else if row_starts(tokens, position + 1) {
                    keys.push("row_comparison");
                }
            }
            _ if opens_query(tokens, position) => {
                let word_at = |index: Option<usize>| index.and_then(|index| word(&tokens[index]));
                let set_distinct = word_at(before) == Some("distinct")
                    && word_at(before.and_then(|index| index.checked_sub(1)))
                        .is_some_and(|word| ["union", "intersect", "except"].contains(&word));
                let quantified = set_distinct
                    || word_at(before).is_some_and(|word| QUERY_OPENERS.contains(&word));
                let row_compared = before
                    .is_some_and(|index| comparison(index) && row_before(index.checked_sub(1)));
                if !quantified && !row_compared {
                    keys.push("scalar_subquery");
                }
            }
            _ => {}
        }
    }
    keys
}

/// Whether the `json_object(` whose `(` is at `open` is SQL/JSON's `JSON_OBJECT`, not the older function of text arrays: empty, or with `:`, `VALUE`, `KEY`, `ABSENT`, `RETURNING` or `UNIQUE` at its top level.
fn sql_json_object(tokens: &[Token], open: usize) -> bool {
    let mut depth = 0usize;
    for token in &tokens[open..] {
        match token.kind {
            TokenKind::Char('(' | '[') => depth += 1,
            TokenKind::Char(')' | ']') => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ if depth != 1 => {}
            TokenKind::Char(':') => return true,
            _ if word(token).is_some_and(|word| {
                ["value", "key", "absent", "returning", "unique"].contains(&word)
            }) =>
            {
                return true;
            }
            _ => {}
        }
    }
    tokens
        .get(open + 1)
        .is_some_and(|next| next.kind == TokenKind::Char(')'))
}

/// Whether the `(` at `open` starts a subquery, `( SELECT`.
fn opens_query(tokens: &[Token], open: usize) -> bool {
    tokens
        .get(open)
        .is_some_and(|token| token.kind == TokenKind::Char('('))
        && tokens.get(open + 1).and_then(word) == Some("select")
}

/// Whether `open` opens a parenthesis, and any more inside it, around a `SELECT`, as PostgreSQL reads `ANY ((SELECT ...))`; `false` for a parenthesis around any other expression, which `ANY` reads as an array.
fn parenthesised_query(tokens: &[Token], open: usize) -> bool {
    let mut at = open;
    while tokens
        .get(at)
        .is_some_and(|token| token.kind == TokenKind::Char('('))
    {
        at += 1;
    }
    at > open && tokens.get(at).and_then(word) == Some("select")
}

/// The keys of each `OVERLAPS`: its length form where either period's second value is an interval, a column of that type, an `INTERVAL` string or a cast to it, and its two-ends form otherwise.
fn overlaps_keys(tokens: &[Token], inputs: &[CaseInput]) -> Vec<&'static str> {
    let interval_column = |token: &Token| {
        word(token).is_some_and(|name| {
            inputs.iter().any(|input| {
                input.column.name == name
                    && input
                        .column
                        .data_type
                        .to_ascii_lowercase()
                        .starts_with(INTERVAL_WORD)
            })
        })
    };
    let length = |open: usize, close: usize| {
        let mut depth: usize = 0;
        let comma = (open + 1..close).find(|index| {
            match tokens[*index].kind {
                TokenKind::Char('(') => depth += 1,
                TokenKind::Char(')') => depth = depth.saturating_sub(1),
                TokenKind::Char(',') => return depth == 0,
                _ => {}
            }
            false
        });
        let Some(second) = comma.map(|comma| &tokens[comma + 1..close]) else {
            return false;
        };
        match second {
            [only] => interval_column(only),
            [first, .., cast, last] => {
                word(first) == Some(INTERVAL_WORD)
                    || (cast.kind == TokenKind::Typecast && word(last) == Some(INTERVAL_WORD))
            }
            [first, ..] => word(first) == Some(INTERVAL_WORD),
            [] => false,
        }
    };
    let opening = |close: usize| {
        let mut depth: usize = 0;
        (0..=close).rev().find(|index| {
            match tokens[*index].kind {
                TokenKind::Char(')') => depth += 1,
                TokenKind::Char('(') => {
                    depth -= 1;
                    return depth == 0;
                }
                _ => {}
            }
            false
        })
    };
    let mut keys: Vec<&'static str> = Vec::new();
    for (position, token) in tokens.iter().enumerate() {
        if word(token) != Some("overlaps") {
            continue;
        }
        let left = position
            .checked_sub(1)
            .and_then(|close| opening(close).map(|open| (open, close)));
        let right = closing(tokens, position + 1).map(|close| (position + 1, close));
        let lengths = [left, right]
            .into_iter()
            .flatten()
            .any(|(open, close)| length(open, close));
        keys.push(match lengths {
            true => "overlaps_length",
            false => "overlaps",
        });
    }
    keys
}

/// Whether the parenthesised group whose `(` is at `open` is a row: `ROW` before it, or a comma at its top level, and no call name before it.
fn row_group(tokens: &[Token], open: usize, close: usize) -> bool {
    let named = open
        .checked_sub(1)
        .and_then(|index| tokens.get(index))
        .and_then(word);
    if named == Some("row") {
        return true;
    }
    if named.is_some_and(|word| !ROW_LEADERS.contains(&word)) {
        return false;
    }
    let mut depth: usize = 0;
    tokens[open + 1..close].iter().any(|token| {
        match token.kind {
            TokenKind::Char('(') => depth += 1,
            TokenKind::Char(')') => depth = depth.saturating_sub(1),
            TokenKind::Char(',') => return depth == 0,
            _ => {}
        }
        false
    })
}

/// Whether the token at `close` is the `)` ending a row.
fn row_ends(tokens: &[Token], close: usize) -> bool {
    if tokens
        .get(close)
        .is_none_or(|token| token.kind != TokenKind::Char(')'))
    {
        return false;
    }
    let mut depth: usize = 0;
    for open in (0..=close).rev() {
        match tokens[open].kind {
            TokenKind::Char(')') => depth += 1,
            TokenKind::Char('(') => {
                depth -= 1;
                if depth == 0 {
                    return row_group(tokens, open, close);
                }
            }
            _ => {}
        }
    }
    false
}

/// Whether a row starts at `start`: `ROW (` or a parenthesised group with a comma at its top level.
fn row_starts(tokens: &[Token], start: usize) -> bool {
    let open = match tokens.get(start).and_then(word) {
        Some("row") => start + 1,
        _ => start,
    };
    if tokens
        .get(open)
        .is_none_or(|token| token.kind != TokenKind::Char('('))
    {
        return false;
    }
    closing(tokens, open).is_some_and(|close| row_group(tokens, open, close))
}

/// The position of the `)` closing the `(` at `open`.
fn closing(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth: usize = 0;
    for (position, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            TokenKind::Char('(') => depth += 1,
            TokenKind::Char(')') => {
                depth -= 1;
                if depth == 0 {
                    return Some(position);
                }
            }
            _ => {}
        }
    }
    None
}

/// The keys of the call shapes the aggregate and window forms tell apart: `*`, `DISTINCT`, `ALL`, a plain aggregate, `OVER` a definition or a name.
fn call_shapes(tokens: &[Token]) -> Vec<&'static str> {
    let opens = |position: usize| {
        tokens
            .get(position)
            .is_some_and(|token| token.kind == TokenKind::Char('('))
    };
    let mut keys: Vec<&'static str> = Vec::new();
    for open in (1..tokens.len()).filter(|position| opens(*position)) {
        let Some(name) = word(&tokens[open - 1]) else {
            continue;
        };
        let Some(close) = closing(tokens, open) else {
            continue;
        };
        let mut after = close + 1;
        if tokens.get(after).and_then(word) == Some("filter") && opens(after + 1) {
            match closing(tokens, after + 1) {
                Some(end) => after = end + 1,
                None => continue,
            }
        }
        let star = close == open + 2 && tokens[open + 1].kind == TokenKind::Char('*');
        let first = tokens.get(open + 1).and_then(word);
        let key = match tokens.get(after).and_then(word) {
            Some("over") => match (star, opens(after + 1)) {
                (true, true) => "window_star_definition",
                (true, false) => "window_star_name",
                (false, true) => "window_call_definition",
                (false, false) => "window_call_name",
            },
            Some("within") => continue,
            _ if star => "aggregate_star",
            _ if first == Some("distinct") => "aggregate_distinct",
            _ if first == Some("all") => "aggregate_all",
            _ if AGGREGATES.contains(&name) => "aggregate_call",
            _ => continue,
        };
        keys.push(key);
    }
    keys
}

/// The key of a join with an `ON` condition, which the tree keys like a join `USING` columns: the first `ON` at a `JOIN`'s own level, outside parentheses, before another join or clause.
fn join_on(tokens: &[Token]) -> Option<&'static str> {
    let joins = tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| word(token) == Some("join"));
    for (position, _) in joins {
        let mut depth: usize = 0;
        for token in &tokens[position + 1..] {
            match (token.kind, depth) {
                (TokenKind::Char('('), _) => depth += 1,
                (TokenKind::Char(')'), 0) => break,
                (TokenKind::Char(')'), _) => depth -= 1,
                (_, 0) if word(token) == Some("on") => return Some("join_on"),
                (_, 0) if word(token).is_some_and(|word| JOIN_ENDS.contains(&word)) => break,
                _ => {}
            }
        }
    }
    None
}

/// The keys of the `TABLE` and `VALUES` commands where a query starts: first, after `(`, or after a set operator; elsewhere `TABLE` and `VALUES` belong to other statements, such as `CREATE TABLE` and `INSERT ... VALUES`.
fn query_commands(tokens: &[Token]) -> Vec<&'static str> {
    let starts_query = |position: usize| match position.checked_sub(1).map(|index| &tokens[index]) {
        None => true,
        Some(before) if before.kind == TokenKind::Char('(') => true,
        Some(before) => word(before).is_some_and(|word| {
            ["union", "intersect", "except", "all", "distinct"].contains(&word)
        }),
    };
    tokens
        .iter()
        .enumerate()
        .filter(|(position, _)| starts_query(*position))
        .filter_map(|(_, token)| match word(token) {
            Some("table") => Some("table_command"),
            Some("values") => Some("values_command"),
            _ => None,
        })
        .collect()
}

/// The key of a column qualified by its relation, `relation.column`: two names joined by a dot, not part of a longer dotted name or a call, and not where a relation, type, collation or target is named, nor after a plain name, where it is a column definition's type.
fn qualified_column(tokens: &[Token]) -> Option<&'static str> {
    let name = |token: &Token| word(token).is_some() || token.kind == TokenKind::QuotedIdent;
    let kind_at = |position: Option<usize>| {
        position
            .and_then(|index| tokens.get(index))
            .map(|token| token.kind)
    };
    (1..tokens.len().saturating_sub(1))
        .filter(|dot| tokens[*dot].kind == TokenKind::Char('.'))
        .any(|dot| {
            let before = dot.checked_sub(2);
            name(&tokens[dot - 1])
                && name(&tokens[dot + 1])
                && !matches!(
                    kind_at(before),
                    Some(
                        TokenKind::Char('.' | ',')
                            | TokenKind::Typecast
                            | TokenKind::Ident
                            | TokenKind::QuotedIdent
                    )
                )
                && !before
                    .and_then(|index| word(&tokens[index]))
                    .is_some_and(|word| NOT_COLUMN_BEFORE.contains(&word))
                && !matches!(kind_at(Some(dot + 2)), Some(TokenKind::Char('.' | '(')))
        })
        .then_some("qualified_column")
}

/// The key of a field selected from a parenthesised row, as `(c).f` or `(c).*`; a qualified column or name is not one.
fn field_selection(tokens: &[Token]) -> Option<&'static str> {
    tokens
        .windows(3)
        .any(|three| {
            three[0].kind == TokenKind::Char(')')
                && three[1].kind == TokenKind::Char('.')
                && (word(&three[2]).is_some()
                    || matches!(three[2].kind, TokenKind::QuotedIdent | TokenKind::Char('*')))
        })
        .then_some("field_selection")
}

/// The key of a row constructor: `ROW (` or a parenthesised list in an expression, not a query, a `VALUES` row or the list of `DISTINCT ON`.
fn row_constructor(tokens: &[Token]) -> Option<&'static str> {
    let word_at = |index: Option<usize>| index.and_then(|index| tokens.get(index)).and_then(word);
    (0..tokens.len())
        .filter(|open| tokens[*open].kind == TokenKind::Char('('))
        .any(|open| {
            let before = open.checked_sub(1);
            closing(tokens, open).is_some_and(|close| row_group(tokens, open, close))
                && !opens_query(tokens, open)
                && !values_row(tokens, open)
                && !(word_at(before) == Some("on")
                    && word_at(before.and_then(|index| index.checked_sub(1))) == Some("distinct"))
        })
        .then_some("row_constructor")
}

/// Whether the `(` at `open` starts a row of a `VALUES` list: after `VALUES`, or after a comma following such a row.
fn values_row(tokens: &[Token], open: usize) -> bool {
    let mut open = open;
    loop {
        let Some(before) = open.checked_sub(1) else {
            return false;
        };
        if word(&tokens[before]) == Some("values") {
            return true;
        }
        if tokens[before].kind != TokenKind::Char(',') {
            return false;
        }
        let Some(previous) = before
            .checked_sub(1)
            .and_then(|close| opening(tokens, close))
        else {
            return false;
        };
        open = previous;
    }
}

/// The position of the `(` opening the `)` at `close`.
fn opening(tokens: &[Token], close: usize) -> Option<usize> {
    if tokens.get(close)?.kind != TokenKind::Char(')') {
        return None;
    }
    let mut depth: usize = 0;
    for position in (0..=close).rev() {
        match tokens[position].kind {
            TokenKind::Char(')') => depth += 1,
            TokenKind::Char('(') => {
                depth -= 1;
                if depth == 0 {
                    return Some(position);
                }
            }
            _ => {}
        }
    }
    None
}

/// The keys of how calls name their arguments: every argument named with `=>` or `:=`, or the two notations mixed either way round, though PostgreSQL refuses a positional argument after a named one, read from the separator after each argument's first token.
fn argument_notations(tokens: &[Token]) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = Vec::new();
    let calls = (1..tokens.len()).filter(|open| {
        tokens[*open].kind == TokenKind::Char('(') && word(&tokens[open - 1]).is_some()
    });
    for open in calls {
        let Some(close) = closing(tokens, open) else {
            continue;
        };
        let mut separators: Vec<Option<TokenKind>> = Vec::new();
        let (mut depth, mut start): (usize, usize) = (0, open + 1);
        for position in open + 1..=close {
            match (tokens[position].kind, depth) {
                (TokenKind::Char('('), _) => depth += 1,
                (TokenKind::Char(')'), 0) | (TokenKind::Char(','), 0) => {
                    let separator = tokens
                        .get(start + 1)
                        .map(|token| token.kind)
                        .filter(|kind| {
                            start + 1 < position
                                && matches!(kind, TokenKind::EqualsGreater | TokenKind::ColonEquals)
                        });
                    separators.push(separator);
                    start = position + 1;
                }
                (TokenKind::Char(')'), _) => depth -= 1,
                _ => {}
            }
        }
        match separators.first() {
            Some(Some(_)) => keys.extend(separators.iter().flatten().map(|kind| match kind {
                TokenKind::EqualsGreater => "named_arrow",
                _ => "named_colon_equals",
            })),
            Some(None) if separators.iter().any(Option::is_some) => keys.push("mixed_notation"),
            _ => {}
        }
        if matches!(separators.first(), Some(Some(_))) && separators.contains(&None) {
            keys.push("mixed_notation");
        }
    }
    keys
}

/// Whether the token is a string literal of any quoting.
fn is_string(token: &Token) -> bool {
    matches!(
        token.kind,
        TokenKind::String | TokenKind::EscapeString | TokenKind::DollarString
    )
}

/// Where cast target types start: after `::`, after the `AS` of `CAST ( ... AS`, and at the first of the type words before a typed string.
fn type_starts(tokens: &[Token]) -> Vec<usize> {
    let mut starts: Vec<usize> = Vec::new();
    let mut casts: Vec<usize> = Vec::new();
    let mut depth: usize = 0;
    for (position, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::Typecast => starts.push(position + 1),
            TokenKind::Char('(') => {
                depth += 1;
                if position
                    .checked_sub(1)
                    .and_then(|index| tokens.get(index))
                    .and_then(word)
                    == Some("cast")
                {
                    casts.push(depth);
                }
            }
            TokenKind::Char(')') => {
                if casts.last() == Some(&depth) {
                    casts.pop();
                }
                depth = depth.saturating_sub(1);
            }
            _ if word(token) == Some("as") && casts.last() == Some(&depth) => {
                starts.push(position + 1);
            }
            _ => {}
        }
    }
    let typed_strings = tokens
        .windows(2)
        .enumerate()
        .filter_map(|(position, pair)| {
            (word(&pair[0]).is_some_and(|word| TYPE_WORDS.contains(&word)) && is_string(&pair[1]))
                .then_some(position)
        });
    for end in typed_strings {
        if zone_of_at(tokens, end) {
            continue;
        }
        let mut start = end;
        while start > 0
            && tokens
                .get(start - 1)
                .and_then(word)
                .is_some_and(|word| TYPE_WORDS.contains(&word) || TYPE_PHRASE_WORDS.contains(&word))
        {
            start -= 1;
        }
        starts.push(start);
    }
    starts
}

/// The key of the type named at `start`, by the PostgreSQL type it is, not how classify folds it.
fn type_key(tokens: &[Token], start: usize) -> Option<&'static str> {
    let at = |offset: usize| tokens.get(start + offset).and_then(word);
    let opens = tokens
        .get(start + 1)
        .is_some_and(|next| next.kind == TokenKind::Char('('));
    Some(match at(0)? {
        "boolean" | "bool" => "type_boolean",
        "smallint" | "int2" => "type_smallint",
        "integer" | "int" | "int4" => "type_integer",
        "bigint" | "int8" => "type_bigint",
        "real" | "float4" => "type_real",
        "float" if opens => "type_float_precision",
        "double" | "float8" | "float" => "type_double_precision",
        "numeric" | "decimal" | "dec" => "type_numeric",
        "text" => "type_text",
        "varchar" => "type_character_varying",
        "character" | "char" => match at(1) {
            Some("varying") => "type_character_varying",
            _ => "type_character",
        },
        "bit" => match at(1) {
            Some("varying") => "type_bit_varying",
            _ => "type_bit",
        },
        "varbit" => "type_bit_varying",
        "uuid" => "type_uuid",
        "date" => "type_date",
        "time" | "timestamp" => {
            let mut next = start + 1;
            if opens {
                next = closing(tokens, next)? + 1;
            }
            let zoned = tokens.get(next).and_then(word) == Some("with")
                && tokens.get(next + 1).and_then(word) == Some("time")
                && tokens.get(next + 2).and_then(word) == Some("zone");
            match (at(0)?, zoned) {
                ("time", false) => "type_time",
                ("time", true) => "type_time_with_time_zone",
                (_, false) => "type_timestamp",
                (_, true) => "type_timestamp_with_time_zone",
            }
        }
        "timetz" => "type_time_with_time_zone",
        "timestamptz" => "type_timestamp_with_time_zone",
        "interval" if at(1).is_some_and(|field| INTERVAL_FIELDS.contains(&field)) => {
            "type_interval_fields"
        }
        "interval" => "type_interval",
        "bytea" => "type_bytea",
        "name" => "type_name",
        "json" => "type_json",
        "jsonb" => "type_jsonb",
        _ => return None,
    })
}
