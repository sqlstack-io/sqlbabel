//! Pattern matches: LIKE, ILIKE, SIMILAR TO and regular expressions, each pattern read only where LIKE or RE2 reads it as PostgreSQL does.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::guarded;
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::expressions::strings::{
    ascii_case, is_text_like, literal_text, text_sql, wrong,
};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    field, flag, outside, refused, refused_function, understood,
};
use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::postgres::conversion::constants::{
    ARE_DIRECTOR, ASCII_LOWER, ASCII_UPPER, DOT_MATCHES_NEWLINE, ILIKE_KIND, INVALID_ESCAPE_ERROR,
    PATTERN_OPERATOR_CHARACTERS, PATTERN_OPERATOR_TEST, PATTERN_RULE, PREFIX_OPERATOR, REGEX_ARITY,
    REGEX_FUNCTIONS, REGEX_GROUP_OPTIONS, SPLIT_ANCHORS, SPLIT_PATTERN_TEST, SUBSTRING_FUNCTION,
    UNMATCHED_REGEX_CHARACTERS, UNMATCHED_REGEX_TEST, UNREAD_PATTERN_ERROR,
    UNREAD_REPLACEMENT_ERROR,
};
use crate::postgres::conversion::models::{Emitted, PostgresType};

/// How much of a regular expression a rule reads.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    /// A match test: anything but backslash escapes, brackets, bounds and `(?` groups, which RE2 and ARE read alike for whether text matches.
    Test,
    /// An extraction: only text, `.`, `^` and `$`, so every match at a position has one length and RE2 and ARE pick the same one.
    Extract,
    /// A split: an extraction's text without `^` or `$`, whose empty matches RE2 splits at and ARE does not.
    Split,
}

/// Whether a literal pattern holds what no rule reads for `reading`.
fn unread(pattern: &str, reading: Reading) -> bool {
    match reading {
        Reading::Test => {
            pattern.contains(UNMATCHED_REGEX_CHARACTERS)
                || pattern.contains(REGEX_GROUP_OPTIONS)
                || pattern.starts_with(ARE_DIRECTOR)
                || quantified_anchor(pattern)
        }
        Reading::Extract => pattern.contains(PATTERN_OPERATOR_CHARACTERS),
        Reading::Split => {
            pattern.contains(PATTERN_OPERATOR_CHARACTERS) || pattern.contains(SPLIT_ANCHORS)
        }
    }
}

/// Whether `^` or `$` carries a quantifier, which ARE rejects and RE2 reads.
fn quantified_anchor(pattern: &str) -> bool {
    pattern
        .as_bytes()
        .windows(2)
        .any(|pair| matches!(pair, [b'^' | b'$', b'*' | b'+' | b'?']))
}

/// The RE2 test of a pattern a column holds for what no rule reads for `reading`.
fn unread_test(reading: Reading) -> &'static str {
    match reading {
        Reading::Test => UNMATCHED_REGEX_TEST,
        Reading::Extract => PATTERN_OPERATOR_TEST,
        Reading::Split => SPLIT_PATTERN_TEST,
    }
}

/// Whether `value` is text a pattern matches: `text`, `varchar`, `name` or NULL, not `character(n)`, whose padding PostgreSQL matches its own way.
fn matchable(value: &Emitted) -> bool {
    is_text_like(value) && !matches!(value.data_type, PostgresType::Bpchar { .. })
}

/// The refusal of `operation` on operands a rule does not match: a missing rule where PostgreSQL accepts them, as it does `character(n)`, and `bytea` where `bytea_too`.
fn unmatched(
    kind: &str,
    operation: &str,
    (left, right): (&Emitted, &Emitted),
    bytea_too: bool,
) -> Refusal {
    let bytea_side = |value: &Emitted| {
        value.data_type == PostgresType::Bytea
            || literal_text(value).is_some()
            || value.data_type == PostgresType::Null
    };
    let bytea = bytea_too
        && bytea_side(left)
        && bytea_side(right)
        && (left.data_type == PostgresType::Bytea || right.data_type == PostgresType::Bytea);
    let (left_type, right_type) = (left.data_type.name(), right.data_type.name());
    match (is_text_like(left) && is_text_like(right)) || bytea {
        true => refused(
            kind,
            format!("no rule converts {operation} of {left_type} and {right_type}"),
        ),
        false => outside(
            kind,
            format!("PostgreSQL has no {operation} of {left_type} and {right_type}"),
        ),
    }
}

/// A regular expression as RE2 SQL, `prefix` before it, ASCII-folded when `folded`; with the SQL test true when a column's pattern holds what no rule reads.
fn regex(
    kind: &str,
    pattern: &Emitted,
    (reading, prefix, folded): (Reading, &str, bool),
) -> Result<(String, Option<String>), Refusal> {
    if let Some(text) = literal_text(pattern) {
        if unread(text, reading) {
            return Err(refused(
                kind,
                format!("no rule reads the regular expression `{text}` as PostgreSQL does"),
            ));
        }
        let text = match folded {
            true => text.to_ascii_lowercase(),
            false => text.to_owned(),
        };
        let option = match text.contains('.') || prefix.contains('.') {
            true => DOT_MATCHES_NEWLINE,
            false => "",
        };
        return Ok((quoted_text(&format!("{option}{prefix}{text}")), None));
    }
    if pattern.data_type == PostgresType::Null {
        return Ok(("NULL".to_owned(), None));
    }
    let p = &pattern.sql;
    let sql = match folded {
        true => ascii_case(p, ASCII_UPPER, ASCII_LOWER),
        false => p.clone(),
    };
    Ok((
        format!("('{DOT_MATCHES_NEWLINE}{prefix}' || {sql})"),
        Some(format!("regexp_matches({p}, '{}')", unread_test(reading))),
    ))
}

/// `sql` behind the test a pattern needs: NULL where an operand is, as these functions are strict, then raising where the pattern holds what no rule reads.
fn read_only(args: &[Emitted], test: Option<String>, sql: &str, duckdb_type: &str) -> String {
    let checks: Vec<(String, String)> = test
        .into_iter()
        .map(|test| (test, quoted_text(UNREAD_PATTERN_ERROR)))
        .collect();
    checked(args, &checks, sql, duckdb_type)
}

/// `sql` behind `checks`, each after the strict NULL test of `args`; `sql` alone when there are none.
fn checked(args: &[Emitted], checks: &[(String, String)], sql: &str, duckdb_type: &str) -> String {
    match checks.is_empty() {
        true => sql.to_owned(),
        false => guarded(args, checks, sql, duckdb_type),
    }
}

/// `x ~ p`, `x ~* p`, their negations, and `x ^@ p`, the prefix test.
pub(crate) fn regex_operator(
    name: &str,
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let kind = format!("operator {name}");
    if !matchable(left) || !matchable(right) {
        return Err(unmatched(&kind, name, (left, right), false));
    }
    let _rule = site.log.rule(PATTERN_RULE);
    if name == PREFIX_OPERATOR {
        return Ok(typed(
            format!("starts_with({}, {})", left.sql, right.sql),
            PostgresType::Boolean,
        ));
    }
    let folded = name.ends_with('*');
    let (pattern, test) = regex(&kind, right, (Reading::Test, "", folded))?;
    let x = match folded {
        true => ascii_case(&left.sql, ASCII_UPPER, ASCII_LOWER),
        false => left.sql.clone(),
    };
    let matched = format!("regexp_matches({x}, {pattern})");
    let sql = match name.starts_with('!') {
        true => format!("(NOT {matched})"),
        false => matched,
    };
    Ok(typed(
        read_only(&[left.clone(), right.clone()], test, &sql, "BOOLEAN"),
        PostgresType::Boolean,
    ))
}

/// `x [NOT] LIKE p [ESCAPE e]` and `ILIKE`, the escape a backslash by default; ILIKE folds ASCII letters only, as the C collation does.
pub(crate) fn like(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let like = understood(
        payload,
        kind,
        &["left", "right", "escape", "negated", "quantifier"],
    )?;
    if !field(like, "quantifier").is_null() {
        return Err(refused(
            kind,
            "no rule converts LIKE ANY or LIKE ALL".to_owned(),
        ));
    }
    let left = expression(field(like, "left"), site)?;
    let right = expression(field(like, "right"), site)?;
    let escape = match field(like, "escape") {
        Value::Null => "\\".to_owned(),
        node => {
            let escape = expression(node, site)?;
            match literal_text(&escape) {
                Some(text) if text.len() <= 1 => text.to_owned(),
                _ => {
                    return Err(refused(
                        kind,
                        "no rule converts an escape other than one written single-byte character"
                            .to_owned(),
                    ));
                }
            }
        }
    };
    if !matchable(&left) || !matchable(&right) {
        return Err(unmatched(kind, "LIKE", (&left, &right), true));
    }
    let _rule = site.log.rule(PATTERN_RULE);
    let folded = kind == ILIKE_KIND;
    let fold = |sql: &str| match folded {
        true => ascii_case(sql, ASCII_UPPER, ASCII_LOWER),
        false => sql.to_owned(),
    };
    if folded
        && escape
            .chars()
            .any(|character| character.is_ascii_alphabetic())
    {
        return Err(refused(
            kind,
            "no rule converts ILIKE with a letter as its escape".to_owned(),
        ));
    }
    let (pattern, needs_escape) = match literal_text(&right) {
        Some(text) => {
            if !escape.is_empty() && ends_in_escape(text, &escape) {
                return Err(outside(
                    kind,
                    "PostgreSQL rejects a LIKE pattern ending in its escape".to_owned(),
                ));
            }
            let text = match folded {
                true => text.to_ascii_lowercase(),
                false => text.to_owned(),
            };
            let needs = !escape.is_empty() && text.contains(escape.as_str());
            (quoted_text(&text), needs)
        }
        None => (fold(&right.sql), !escape.is_empty()),
    };
    let clause = match needs_escape {
        true => format!(" ESCAPE {}", quoted_text(&escape)),
        false => String::new(),
    };
    let not = match flag(like, "negated") {
        true => "NOT ",
        false => "",
    };
    Ok(typed(
        format!("({} {not}LIKE {pattern}{clause})", fold(&left.sql)),
        PostgresType::Boolean,
    ))
}

/// Whether `pattern` ends in an unescaped `escape`, which PostgreSQL rejects.
fn ends_in_escape(pattern: &str, escape: &str) -> bool {
    let mut characters = pattern.chars();
    while let Some(character) = characters.next() {
        if character.to_string() == escape && characters.next().is_none() {
            return true;
        }
    }
    false
}

/// `x [NOT] SIMILAR TO p` without an escape, for patterns of text, `%` and `_` only, which LIKE reads alike.
pub(crate) fn similar(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let similar = understood(payload, "similar_to", &["this", "pattern", "escape", "not"])?;
    if !field(similar, "escape").is_null() {
        return Err(refused(
            "similar_to",
            "no rule converts SIMILAR TO with an escape".to_owned(),
        ));
    }
    let left = expression(field(similar, "this"), site)?;
    let right = expression(field(similar, "pattern"), site)?;
    if !matchable(&left) || !matchable(&right) {
        return Err(unmatched(
            "similar_to",
            "SIMILAR TO",
            (&left, &right),
            false,
        ));
    }
    let _rule = site.log.rule(PATTERN_RULE);
    let test = match literal_text(&right) {
        Some(text) if text.contains(PATTERN_OPERATOR_CHARACTERS) => {
            return Err(refused(
                "similar_to",
                format!("no rule reads the SIMILAR TO pattern `{text}` as PostgreSQL does"),
            ));
        }
        Some(_) => None,
        None => Some(format!(
            "regexp_matches({}, '{PATTERN_OPERATOR_TEST}')",
            right.sql
        )),
    };
    let not = match flag(similar, "not") {
        true => "NOT ",
        false => "",
    };
    let sql = format!("({} {not}LIKE {})", left.sql, right.sql);
    Ok(typed(
        read_only(&[left, right], test, &sql, "BOOLEAN"),
        PostgresType::Boolean,
    ))
}

/// The regular expression functions, and `substring(x from p)`; `None` when `name` is neither.
pub(crate) fn pattern_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let text = |value: &Emitted| {
        matches!(
            value.data_type,
            PostgresType::Text
                | PostgresType::Varchar
                | PostgresType::Name
                | PostgresType::Bpchar { .. }
        )
    };
    let regex_substring = name == SUBSTRING_FUNCTION
        && matches!(args, [_, pattern] | [_, pattern, _] if text(pattern))
        && args
            .get(2)
            .is_none_or(|escape| text(escape) || escape.data_type == PostgresType::Null);
    if !(REGEX_FUNCTIONS.contains(&name) || regex_substring) {
        return None;
    }
    let _rule = site.log.rule(PATTERN_RULE);
    Some(pattern_call(name, name, args))
}

/// One regular expression or splitting function, `name` as written and `function` the scalar it computes as.
fn pattern_call(name: &str, function: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    let within = REGEX_ARITY
        .iter()
        .any(|(known, most)| *known == name && (2..=*most).contains(&args.len()));
    if !args.iter().all(matchable) {
        let taken = args.iter().take(2).all(is_text_like)
            && args
                .iter()
                .all(|value| is_text_like(value) || value.data_type.is_integral());
        return Err(match within && taken {
            true => untaken(name),
            false => wrong(name, args),
        });
    }
    let sqls: Vec<String> = args.iter().map(text_sql).collect();
    match (function, args) {
        ("regexp_like", [_, pattern]) => {
            let (p, test) = regex(name, pattern, (Reading::Test, "", false))?;
            Ok(typed(
                read_only(
                    args,
                    test,
                    &format!("regexp_matches({}, {p})", sqls[0]),
                    "BOOLEAN",
                ),
                PostgresType::Boolean,
            ))
        }
        ("regexp_count", [_, pattern]) => {
            let (p, test) = regex(name, pattern, (Reading::Extract, "", false))?;
            Ok(typed(
                read_only(
                    args,
                    test,
                    &format!("CAST(len(regexp_extract_all({}, {p})) AS INTEGER)", sqls[0]),
                    "INTEGER",
                ),
                PostgresType::Integer,
            ))
        }
        ("regexp_instr", [_, pattern]) => {
            let (p, test) = regex(name, pattern, (Reading::Extract, "", false))?;
            let (before, _) = regex(name, pattern, (Reading::Extract, "^(.*?)", false))?;
            let x = &sqls[0];
            Ok(typed(
                read_only(
                    args,
                    test,
                    &format!(
                        "(CASE WHEN NOT regexp_matches({x}, {p}) THEN 0 \
                         ELSE CAST(length(regexp_extract({x}, {before}, 1)) + 1 AS INTEGER) END)"
                    ),
                    "INTEGER",
                ),
                PostgresType::Integer,
            ))
        }
        ("regexp_substr" | "substring", [_, pattern]) => {
            let (p, test) = regex(name, pattern, (Reading::Extract, "", false))?;
            let x = &sqls[0];
            Ok(typed(
                read_only(
                    args,
                    test,
                    &format!(
                        "(CASE WHEN regexp_matches({x}, {p}) THEN regexp_extract({x}, {p}) END)"
                    ),
                    "VARCHAR",
                ),
                PostgresType::Text,
            ))
        }
        ("regexp_replace", [_, pattern, replacement, flags @ ..]) if flags.len() <= 1 => {
            let global = match flags.first().map(literal_text) {
                None | Some(Some("")) => "",
                Some(Some("g")) => ", 'g'",
                Some(_) => {
                    return Err(refused_function(
                        name,
                        "no rule converts regexp_replace flags other than g".to_owned(),
                    ));
                }
            };
            let (p, test) = regex(name, pattern, (Reading::Extract, "", false))?;
            let mut checks: Vec<(String, String)> = test
                .into_iter()
                .map(|test| (test, quoted_text(UNREAD_PATTERN_ERROR)))
                .collect();
            match literal_text(replacement) {
                Some(text) if text.contains('\\') => {
                    return Err(refused_function(
                        name,
                        "no rule reads the escapes of a regexp_replace replacement".to_owned(),
                    ));
                }
                Some(_) => {}
                None => checks.push((
                    format!("strpos({}, '\\') > 0", sqls[2]),
                    quoted_text(UNREAD_REPLACEMENT_ERROR),
                )),
            }
            Ok(typed(
                checked(
                    args,
                    &checks,
                    &format!("regexp_replace({}, {p}, {}{global})", sqls[0], sqls[2]),
                    "VARCHAR",
                ),
                PostgresType::Text,
            ))
        }
        ("substring", [_, pattern, escape]) => similar_substring(
            (&args[0], &sqls[0]),
            (pattern, &sqls[1]),
            (escape, &sqls[2]),
        ),
        ("regexp_match" | "regexp_split_to_array", [_, _])
            if args
                .iter()
                .any(|value| value.data_type == PostgresType::Null) =>
        {
            Ok(typed(
                "CAST(NULL AS VARCHAR[])".to_owned(),
                PostgresType::TextArray,
            ))
        }
        ("regexp_match", [_, pattern]) => {
            let (p, test) = regex(name, pattern, (Reading::Extract, "", false))?;
            let x = &sqls[0];
            Ok(typed(
                read_only(
                    args,
                    test,
                    &format!(
                        "(CASE WHEN regexp_matches({x}, {p}) THEN [regexp_extract({x}, {p})] END)"
                    ),
                    "VARCHAR[]",
                ),
                PostgresType::TextArray,
            ))
        }
        ("regexp_split_to_array", [_, pattern]) => {
            let (p, test) = regex(name, pattern, (Reading::Split, "", false))?;
            // DuckDB 2.0.1 splits empty text by an empty pattern into no part; PostgreSQL returns one empty part.
            let split = match literal_text(pattern) {
                Some("") => format!(
                    "(CASE WHEN {0} = '' THEN [''] ELSE string_split_regex({0}, {p}) END)",
                    sqls[0]
                ),
                _ => format!("string_split_regex({}, {p})", sqls[0]),
            };
            let checks: Vec<(String, String)> = test
                .into_iter()
                .map(|test| (test, quoted_text(UNREAD_PATTERN_ERROR)))
                .collect();
            Ok(typed(
                guarded(args, &checks, &split, "VARCHAR[]"),
                PostgresType::TextArray,
            ))
        }
        ("string_to_array", [_, delimiter]) => Ok(typed(
            string_to_array(&sqls[0], delimiter, &sqls[1]),
            PostgresType::TextArray,
        )),
        _ if within => Err(untaken(name)),
        _ => Err(wrong(name, args)),
    }
}

/// `substring(x SIMILAR p ESCAPE e)`, also written `substring(x FROM p FOR e)`: `x` where it matches the whole pattern, which LIKE reads alike while the pattern holds no regular expression operator and no escape. An escape of more than one character raises: always when the pattern and escape are literals, which PostgreSQL's planner folds, else only on a row where no argument is NULL.
fn similar_substring(
    (value, x): (&Emitted, &str),
    (pattern, p): (&Emitted, &str),
    (escape, e): (&Emitted, &str),
) -> Result<Emitted, Refusal> {
    let name = SUBSTRING_FUNCTION;
    let escape_text = literal_text(escape);
    if let Some(text) = literal_text(pattern)
        && (text.contains(PATTERN_OPERATOR_CHARACTERS)
            || escape_text.is_some_and(|written| !written.is_empty() && text.contains(written)))
    {
        return Err(refused_function(
            name,
            format!(
                "no rule reads the SIMILAR pattern `{text}` with its escape as PostgreSQL does"
            ),
        ));
    }
    let raise = |message: &str| format!("CAST(error({}) AS VARCHAR)", quoted_text(message));
    let invalid = raise(&format!("{ARGUMENT_REJECTED}: {INVALID_ESCAPE_ERROR}"));
    let long_escape = escape_text.is_some_and(|written| written.chars().count() > 1);
    if long_escape && pattern.literal.is_some() {
        return Ok(typed(invalid, PostgresType::Text));
    }
    if [value, pattern, escape]
        .iter()
        .any(|argument| argument.data_type == PostgresType::Null)
    {
        return Ok(typed(
            "CAST(NULL AS VARCHAR)".to_owned(),
            PostgresType::Text,
        ));
    }
    let nulls: Vec<String> = [(value, x), (pattern, p), (escape, e)]
        .iter()
        .filter(|(argument, _)| argument.literal.is_none())
        .map(|(_, sql)| format!("{sql} IS NULL"))
        .collect();
    let mut whens: Vec<(String, String)> = Vec::new();
    if !nulls.is_empty() {
        whens.push((nulls.join(" OR "), "NULL".to_owned()));
    }
    if long_escape {
        whens.push(("TRUE".to_owned(), invalid));
        return Ok(typed(case_of(&whens), PostgresType::Text));
    }
    if escape_text.is_none() {
        whens.push((format!("length({e}) > 1"), invalid));
    }
    let unread = match (literal_text(pattern), escape_text) {
        (Some(_), Some(_)) => None,
        (Some(_), None) => Some(format!("{e} <> '' AND strpos({p}, {e}) > 0")),
        (None, Some("")) => Some(format!("regexp_matches({p}, '{PATTERN_OPERATOR_TEST}')")),
        (None, Some(_)) => Some(format!(
            "regexp_matches({p}, '{PATTERN_OPERATOR_TEST}') OR strpos({p}, {e}) > 0"
        )),
        (None, None) => Some(format!(
            "regexp_matches({p}, '{PATTERN_OPERATOR_TEST}') OR ({e} <> '' AND strpos({p}, {e}) > 0)"
        )),
    };
    if let Some(test) = unread {
        whens.push((test, raise(UNREAD_PATTERN_ERROR)));
    }
    let clause = match escape_text {
        Some("") => " ESCAPE ''".to_owned(),
        Some(written) if literal_text(pattern).is_some_and(|text| !text.contains(written)) => {
            String::new()
        }
        _ => format!(" ESCAPE {e}"),
    };
    whens.push((format!("{x} LIKE {p}{clause}"), x.to_owned()));
    Ok(typed(case_of(&whens), PostgresType::Text))
}

/// A searched CASE of `whens`, each a test and its result, NULL where none holds.
fn case_of(whens: &[(String, String)]) -> String {
    let cases: Vec<String> = whens
        .iter()
        .map(|(test, result)| format!("WHEN {test} THEN {result}"))
        .collect();
    format!("(CASE {} END)", cases.join(" "))
}

/// `string_to_array(x, d)`: no elements for empty text, its characters for a NULL delimiter, the whole text for an empty one; the branch chosen now for a literal delimiter.
fn string_to_array(x: &str, delimiter: &Emitted, d: &str) -> String {
    let empty = "CAST([] AS VARCHAR[])";
    let split = match literal_text(delimiter) {
        Some("") => format!("[{x}]"),
        Some(_) => format!("string_split({x}, {d})"),
        None => format!(
            "CASE WHEN {d} IS NULL THEN string_split({x}, '') WHEN {d} = '' THEN [{x}] ELSE string_split({x}, {d}) END"
        ),
    };
    format!("(CASE WHEN {x} IS NULL THEN NULL WHEN {x} = '' THEN {empty} ELSE {split} END)")
}

/// The list a set-returning split or match call unnests, `name` its set form: `regexp_matches`, `regexp_split_to_table` or `string_to_table`.
pub(crate) fn split_list(name: &str, list: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    pattern_call(name, list, args)
}

/// The refusal of a regular expression call PostgreSQL takes and no rule converts: one with `character(n)`, flags, a start or an occurrence.
fn untaken(name: &str) -> Refusal {
    refused_function(
        name,
        format!("no rule converts {name} with these arguments"),
    )
}
