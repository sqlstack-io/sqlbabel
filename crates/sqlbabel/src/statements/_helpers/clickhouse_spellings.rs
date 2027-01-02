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

/// Boundaries and clause names in the local effect grammar.
const DELIMITER: &str = ";";
const FORMAT_KEYWORD: &str = "FORMAT";
const EXCEPT_KEYWORD: &str = "EXCEPT";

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

/// Action arguments represented as function nodes in the shared tree are not calls in the SQL.
pub(crate) fn remove_action_calls(mut keys: BTreeSet<String>) -> BTreeSet<String> {
    for (statement, keyword) in [
        ("remove_property", "REMOVE"),
        ("modify_column_setting", "MODIFY SETTING"),
        ("reset_column_setting", "RESET SETTING"),
        ("attach_from", "FROM"),
        ("exchange_tables", "AND"),
        ("rename_table", "TO"),
        ("alter_update", "WHERE"),
        ("insert_except", "EXCEPT"),
        ("insert_format", "FORMAT"),
        ("insert_settings_format", "FORMAT"),
        ("clear_column", "IN PARTITION"),
        ("partition_delete", "IN PARTITION"),
        ("partition_delete", "WHERE"),
        ("partition_update", "IN PARTITION"),
        ("partition_update", "WHERE"),
        ("move_partition", "TO TABLE"),
        ("add_constraint", "CHECK"),
        ("add_projection", "SELECT"),
        ("add_projection", "ORDER BY"),
        ("add_index", "TYPE"),
        ("add_index", "GRANULARITY"),
        ("codec_fpc", "FPC"),
        ("codec_gcd", "GCD"),
    ] {
        if keys.contains(&format!("{SPELLING}stmt_{statement}")) {
            keys.remove(&format!("fn:{keyword}"));
            keys.remove(&format!("call:{keyword}"));
            if keyword == FORMAT_KEYWORD {
                keys.remove("spelling:format_scalar");
            }
            if keyword == EXCEPT_KEYWORD {
                keys.remove("spelling:plain_star");
                keys.remove("spelling:star_except");
            }
        }
    }
    keys
}

/// The written operations, including the documented two-statement partition copy.
pub(crate) fn clickhouse_effect_spellings(sql: &str) -> BTreeSet<String> {
    let tokens: Vec<String> = lex(sql)
        .into_iter()
        .filter(|token| token.kind.is_significant())
        .map(|token| token.value.to_ascii_uppercase())
        .collect();
    let words: Vec<&str> = tokens.iter().map(String::as_str).collect();
    let mut keys: BTreeSet<String> = words
        .split(|word| *word == DELIMITER)
        .filter_map(operation)
        .map(|key| format!("{SPELLING}stmt_{key}"))
        .collect();
    if matches!(words.as_slice(), ["CREATE", "TABLE", target, "AS", source, ";", "ALTER", "TABLE", into, "ATTACH", "PARTITION", "ALL", "FROM", origin] if target == into && source == origin)
    {
        keys.insert(format!("{SPELLING}stmt_copy_partitions"));
    }
    keys
}

/// One operation on an unqualified table or view, without a trailing delimiter.
fn operation(words: &[&str]) -> Option<&'static str> {
    match words {
        ["CREATE", "TABLE", _, "AS", _] => Some("create_like"),
        ["CREATE", "TABLE", _, "CLONE", "AS", _] => Some("clone_table"),
        ["CREATE", "OR", "REPLACE", "TABLE", ..] => Some("replace_table"),
        ["CREATE", "TABLE", _, tail @ ..] => create_table(tail),
        ["CREATE", "VIEW", _, "AS", "SELECT", ..] => Some("create_view"),
        [
            "CREATE",
            "MATERIALIZED",
            "VIEW",
            _,
            "TO",
            _,
            "AS",
            "SELECT",
            ..,
        ] => Some("create_materialized_view"),
        ["ALTER", "TABLE", _, tail @ ..] => alter_table(tail),
        ["DROP", "TABLE", ..] => Some("drop_table"),
        ["DROP", "VIEW", ..] => Some("drop_view"),
        ["ATTACH", "TABLE", _] => Some("attach_table"),
        ["DETACH", "TABLE", _] => Some("detach_table"),
        ["RENAME", "TABLE", _, "TO", _] => Some("rename_table"),
        ["EXCHANGE", "TABLES", _, "AND", _] => Some("exchange_tables"),
        ["TRUNCATE", "TABLE", _] => Some("truncate_table"),
        ["UPDATE", _, "SET", ..] => Some("update"),
        ["DELETE", "FROM", ..] => Some("delete"),
        ["INSERT", "INTO", _, "SELECT", ..] => Some("insert_select"),
        ["INSERT", "INTO", _, "FORMAT", ..] => Some("insert_format"),
        ["INSERT", "INTO", _, "SETTINGS", tail @ ..] if tail.contains(&"FORMAT") => {
            Some("insert_settings_format")
        }
        ["INSERT", "INTO", _, "(", "*", "EXCEPT", ..] if words.contains(&"VALUES") => {
            Some("insert_except")
        }
        ["INSERT", "INTO", _, "VALUES", ..] => Some("insert_values"),
        _ => None,
    }
}

/// A primary key inside the column list and one after ENGINE have different catalogue forms.
fn create_table(words: &[&str]) -> Option<&'static str> {
    let engine = words.windows(2).position(|pair| pair == ["ENGINE", "="])?;
    let tail = &words[engine..];
    let columns = &words[..engine];
    let primary = |part: &[&str]| part.windows(2).any(|pair| pair == ["PRIMARY", "KEY"]);
    if tail.windows(2).any(|pair| pair == ["AS", "SELECT"]) {
        Some("create_select")
    } else if matches!(tail, [.., "COMMENT", text] if text.starts_with('\'')) {
        Some("create_comment")
    } else if primary(tail) {
        Some("create_engine_primary")
    } else if primary(columns) {
        Some("create_primary")
    } else if columns.windows(4).any(|part| {
        matches!(
            part,
            [
                "(" | ",",
                _,
                "INT32" | "INT64" | "UINT32" | "FLOAT64" | "STRING",
                "EPHEMERAL"
            ]
        )
    }) {
        Some("create_ephemeral")
    } else {
        columns
            .windows(3)
            .find_map(|part| match part {
                ["CONSTRAINT", _, "ASSUME"] => Some("create_assume"),
                ["CONSTRAINT", _, "CHECK"] => Some("create_check"),
                ["CODEC", "(", "FPC"] => Some("codec_fpc"),
                ["CODEC", "(", "GCD"] => Some("codec_gcd"),
                ["CODEC", "(", _] => Some("create_codec"),
                _ => None,
            })
            .or(Some("create_engine"))
    }
}

/// The action following the table name, keeping mutations apart from column changes.
fn alter_table(words: &[&str]) -> Option<&'static str> {
    match words {
        ["UPDATE", ..] if words.windows(2).any(|pair| pair == ["IN", "PARTITION"]) => {
            Some("partition_update")
        }
        ["DELETE", "IN", "PARTITION", ..] => Some("partition_delete"),
        ["CLEAR", "COLUMN", _, "IN", "PARTITION", ..] => Some("clear_column"),
        ["MATERIALIZE", "COLUMN", ..] => Some("materialize_column"),
        ["ADD", "CONSTRAINT", ..] => Some("add_constraint"),
        ["DROP", "CONSTRAINT", ..] => Some("drop_constraint"),
        ["ADD", "PROJECTION", ..] => Some("add_projection"),
        ["DROP", "PROJECTION", ..] => Some("drop_projection"),
        ["ADD", "INDEX", ..] => Some("add_index"),
        ["DROP", "INDEX", ..] => Some("drop_index"),
        ["MODIFY", "COMMENT", ..] => Some("table_comment"),
        ["MODIFY", "SETTING", ..] => Some("modify_setting"),
        ["RESET", "SETTING", ..] => Some("reset_setting"),
        ["ATTACH", "PARTITION", _] => Some("attach_partition"),
        ["DETACH", "PARTITION", _] => Some("detach_partition"),
        ["DROP", "PARTITION", _] => Some("drop_partition"),
        ["MOVE", "PARTITION", _, "TO", "TABLE", _] => Some("move_partition"),
        ["REPLACE", "PARTITION", _, "FROM", _] => Some("replace_partition"),
        ["ADD", "COLUMN", ..]
            if words
                .windows(3)
                .any(|part| part == ["MODIFY", "ORDER", "BY"]) =>
        {
            Some("modify_order")
        }
        ["UPDATE", ..] => Some("alter_update"),
        ["DELETE", "WHERE", ..] => Some("alter_delete"),
        ["ATTACH", "PARTITION", _, "FROM", _] => Some("attach_from"),
        ["ADD", "COLUMN", ..] if words.windows(3).any(|part| part == [",", "DROP", "COLUMN"]) => {
            Some("alter_columns")
        }
        ["ADD", "COLUMN", ..] => Some("add_column"),
        ["DROP", "COLUMN", ..] => Some("drop_column"),
        ["COMMENT", "COLUMN", ..] => Some("comment_column"),
        ["MODIFY", "SAMPLE", "BY", ..] => Some("modify_sample"),
        ["REMOVE", "SAMPLE", "BY"] => Some("remove_sample"),
        ["MODIFY", "TTL", ..] => Some("modify_ttl"),
        ["REMOVE", "TTL"] => Some("remove_ttl"),
        ["MODIFY", "QUERY", "SELECT", ..] => Some("modify_query"),
        ["MODIFY", "COLUMN", _, "MODIFY", "SETTING", ..] => Some("modify_column_setting"),
        ["MODIFY", "COLUMN", _, "RESET", "SETTING", ..] => Some("reset_column_setting"),
        ["MODIFY", "COLUMN", _, "REMOVE", ..] => Some("remove_property"),
        ["MODIFY", "COLUMN", ..] => Some("modify_column"),
        ["RENAME", "COLUMN", _, "TO", _] => Some("rename_column"),
        _ => None,
    }
}
