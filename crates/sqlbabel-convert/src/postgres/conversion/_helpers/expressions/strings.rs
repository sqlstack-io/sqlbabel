//! Text functions, `||` and `COLLATE` in the C collation: case changes ASCII letters only, lengths and positions count characters.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::{guarded, rejected};
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    field, outside, outside_function, refused, refused_function, understood,
};
use crate::postgres::conversion::constants::{
    ASCII_ENCODING_ERROR, ASCII_LOWER, ASCII_TABLES, ASCII_UPPER, BIGINT_BITS_MASK, C_COLLATIONS,
    CHARACTER_LIMIT_ERROR, CHARACTER_NUMBER_ERROR, DOTTED_IDENTIFIERS, FIELD_POSITION_ERROR,
    FIRST_SURROGATE, FORMAT_ARGUMENTS_ERROR, IDENTIFIER_WORD, INITCAP_WORDS, INTEGER_BITS_MASK,
    INTEGER_OVERFLOW_ERROR, INVALID_IDENTIFIER_ERROR, LAST_SURROGATE, LENGTH_LIMIT_ERROR,
    MAX_CODE_POINT, MAX_PADDED_LENGTH, MAX_REPEATED_BYTES, NEGATIVE_SUBSTRING_ERROR, NFC_FORM,
    PLAIN_IDENTIFIER, QUOTED_KEYWORDS, SCANNER_SPACES, STRING_FUNCTION_RULE, STRING_FUNCTIONS,
    UNREAD_IDENTIFIER_ERROR, UNREAD_UNISTR_ERROR,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// Whether `value` is text a string function takes: `text`, `varchar`, `name`, `character(n)` or a bare NULL.
pub(crate) fn is_text_like(value: &Emitted) -> bool {
    value.data_type.is_text()
        || matches!(
            value.data_type,
            PostgresType::Bpchar { .. } | PostgresType::Null
        )
}

/// `value`'s SQL as `text`: `character(n)` loses its trailing spaces, as PostgreSQL's cast to `text` drops them.
pub(crate) fn text_sql(value: &Emitted) -> String {
    match value.data_type {
        PostgresType::Bpchar { .. } => format!("rtrim({}, ' ')", value.sql),
        _ => value.sql.clone(),
    }
}

/// The integer a literal argument is, `None` for any other argument.
pub(crate) fn literal_integer(value: &Emitted) -> Option<i64> {
    let Some(Literal::Number(text)) = &value.literal else {
        return None;
    };
    let Ok(number) = text.parse::<i64>() else {
        return None;
    };
    Some(number)
}

/// The text a string literal argument is, `None` for any other argument.
pub(crate) fn literal_text(value: &Emitted) -> Option<&str> {
    match &value.literal {
        Some(Literal::Text(text)) => Some(text),
        _ => None,
    }
}

/// `sql` with the ASCII letters of `from` changed to those of `to`, as the C collation changes case.
pub(crate) fn ascii_case(sql: &str, from: &str, to: &str) -> String {
    format!("translate({sql}, '{from}', '{to}')")
}

/// The refusal of `name` for arguments of these types, which no rule converts.
pub(crate) fn wrong(name: &str, args: &[Emitted]) -> Refusal {
    outside_function(
        name,
        format!(
            "no rule converts {name} of {}",
            args.iter()
                .map(|value| value.data_type.name())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    )
}

/// `sql`, or `bound` where it is less, NULL staying NULL, which DuckDB's `greatest` skips.
pub(crate) fn at_least(sql: &str, bound: i64) -> String {
    format!("(CASE WHEN {sql} < {bound} THEN {bound} ELSE {sql} END)")
}

/// `body` behind `checks`, each raising its quoted message; for checks that are NULL whenever an argument is.
pub(crate) fn raising(checks: &[(String, String)], body: &str, duckdb_type: &str) -> String {
    if checks.is_empty() {
        return body.to_owned();
    }
    let mut sql = String::from("(CASE ");
    for (check, message) in checks {
        sql.push_str(&format!(
            "WHEN {check} THEN CAST(error({message}) AS {duckdb_type}) "
        ));
    }
    sql.push_str(&format!("ELSE {body} END)"));
    sql
}

/// `body` behind `checks` after NULL for a NULL argument, as a strict function returns first; `body` alone without checks.
fn strict(args: &[Emitted], checks: &[(String, String)], body: &str, duckdb_type: &str) -> String {
    match checks.is_empty() {
        true => body.to_owned(),
        false => guarded(args, checks, body, duckdb_type),
    }
}

/// The checks `overlay` makes before it splices: `from + count` within `integer`, then `from` at least 1; a literal `from` leaves out what it cannot fail.
pub(crate) fn overlay_checks(from: &Emitted, count: &str, explicit: bool) -> Vec<(String, String)> {
    let f = &from.sql;
    let literal = literal_integer(from);
    let mut checks: Vec<(String, String)> = Vec::new();
    let bounded = !explicit && literal.is_some_and(|start| start <= i64::from(i32::MAX) / 2);
    if !bounded {
        let below = match explicit {
            true => format!(" OR CAST({f} AS BIGINT) + {count} < {}", i32::MIN),
            false => String::new(),
        };
        checks.push((
            format!("CAST({f} AS BIGINT) + {count} > {}{below}", i32::MAX),
            quoted_text(INTEGER_OVERFLOW_ERROR),
        ));
    }
    if !literal.is_some_and(|start| start >= 1) {
        checks.push((format!("{f} < 1"), rejected(NEGATIVE_SUBSTRING_ERROR)));
    }
    checks
}

/// A text function; `None` when no rule handles `name`.
pub(crate) fn string_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    if !STRING_FUNCTIONS.contains(&name) {
        return None;
    }
    let _rule = site.log.rule(STRING_FUNCTION_RULE);
    Some(string_call(name, args))
}

/// One text function, its arguments typed as PostgreSQL resolves them.
fn string_call(name: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    use PostgresType as T;
    let text = |sql: String| Ok(typed(sql, T::Text));
    let integer = |sql: String| Ok(typed(format!("CAST({sql} AS INTEGER)"), T::Integer));
    let is_int = |value: &Emitted| matches!(value.data_type, T::SmallInt | T::Integer | T::Null);
    let all_text = args.iter().all(is_text_like);
    let s: Vec<String> = args.iter().map(text_sql).collect();
    match (name, args) {
        ("lower" | "casefold", [_]) if all_text => {
            text(ascii_case(&s[0], ASCII_UPPER, ASCII_LOWER))
        }
        ("upper", [_]) if all_text => text(ascii_case(&s[0], ASCII_LOWER, ASCII_UPPER)),
        ("initcap", [_]) if all_text => text(initcap(&s[0])),
        ("length" | "char_length" | "character_length", [_]) if all_text => {
            integer(format!("length({})", s[0]))
        }
        ("octet_length", [x]) if is_text_like(x) => integer(format!("strlen({})", x.sql)),
        ("bit_length", [_]) if all_text => integer(format!("8 * strlen({})", s[0])),
        ("ascii", [_]) if all_text => integer(format!("ascii({})", s[0])),
        ("chr", [n]) if is_int(n) => text(chr(n)),
        ("btrim" | "trim", [_]) if all_text => text(format!("trim({})", s[0])),
        ("ltrim" | "rtrim", [_]) if all_text => text(format!("{name}({})", s[0])),
        ("btrim" | "trim", [_, _]) if all_text => text(format!("trim({}, {})", s[0], s[1])),
        ("ltrim" | "rtrim", [_, _]) if all_text => text(format!("{name}({}, {})", s[0], s[1])),
        ("left", [x, n]) if is_text_like(x) && is_int(n) => {
            text(format!("left({}, {})", s[0], n.sql))
        }
        ("right", [x, n]) if is_text_like(x) && is_int(n) => text(right(&s[0], n)),
        ("lpad" | "rpad", [x, n, fill @ ..])
            if is_text_like(x) && is_int(n) && fill.len() <= 1 && fill.iter().all(is_text_like) =>
        {
            text(pad(name, args, fill.first()))
        }
        ("repeat", [x, n]) if is_text_like(x) && is_int(n) => text(repeat(&s[0], n)),
        ("replace" | "translate", [_, _, _]) if all_text => {
            text(format!("{name}({}, {}, {})", s[0], s[1], s[2]))
        }
        ("reverse", [_]) if all_text => text(format!(
            "array_to_string(list_reverse(string_split({}, '')), '')",
            s[0]
        )),
        ("strpos" | "position", [_, _]) if all_text => {
            integer(format!("strpos({}, {})", s[0], s[1]))
        }
        ("starts_with", [_, _]) if all_text => Ok(typed(
            format!("starts_with({}, {})", s[0], s[1]),
            T::Boolean,
        )),
        ("split_part", [x, d, n]) if is_text_like(x) && is_text_like(d) && is_int(n) => {
            text(split_part(args, &s, n))
        }
        ("substr" | "substring", [x, start, count @ ..])
            if is_text_like(x) && is_int(start) && count.len() <= 1 && count.iter().all(is_int) =>
        {
            text(substring(args, &s[0], start, count.first()))
        }
        ("overlay", [x, placing, from, count @ ..])
            if is_text_like(x)
                && is_text_like(placing)
                && is_int(from)
                && count.len() <= 1
                && count.iter().all(is_int) =>
        {
            let n = count
                .first()
                .map_or_else(|| format!("length({})", s[1]), |n| n.sql.clone());
            let f = &from.sql;
            let rest = match count.first() {
                Some(_) => format!("greatest(CAST({f} AS BIGINT) + {n}, 1)"),
                None => format!("{f} + {n}"),
            };
            let body = format!(
                "(left({x}, {f} - 1) || {r} || substr({x}, {rest}))",
                x = s[0],
                r = s[1]
            );
            let checks = overlay_checks(from, &n, !count.is_empty());
            text(strict(args, &checks, &body, "VARCHAR"))
        }
        ("concat", values) if !values.is_empty() => {
            text(format!("concat({})", concat_values(name, values)?))
        }
        ("concat_ws", [separator, values @ ..])
            if is_text_like(separator) && !values.is_empty() =>
        {
            text(format!(
                "concat_ws({}, {})",
                text_sql(separator),
                concat_values(name, values)?
            ))
        }
        ("md5", [_]) if all_text => text(format!("md5({})", s[0])),
        ("to_hex" | "to_oct" | "to_bin", [n]) if matches!(n.data_type, T::Integer | T::BigInt) => {
            text(radix(name, n))
        }
        ("format", [_]) if all_text => text(format_text(&args[0], &s[0])),
        ("format", [format, ..]) if is_text_like(format) => Err(refused_function(
            name,
            "no rule converts format with arguments".to_owned(),
        )),
        ("quote_literal" | "quote_nullable", [x])
            if is_text_like(x) || x.data_type.is_integral() =>
        {
            let quoted = match x.data_type.is_integral() {
                true => format!("('''' || CAST({} AS VARCHAR) || '''')", x.sql),
                false => format!(
                    "((CASE WHEN strpos({x}, '\\') > 0 THEN 'E' ELSE '' END) || '''' || \
                     replace(replace({x}, '\\', '\\\\'), '''', '''''') || '''')",
                    x = s[0]
                ),
            };
            text(match name {
                "quote_nullable" => format!("coalesce({quoted}, 'NULL')"),
                _ => quoted,
            })
        }
        ("normalize" | "is_normalized", [x, form @ ..]) if is_text_like(x) && form.len() <= 1 => {
            if form.iter().any(|form| literal_text(form) != Some(NFC_FORM)) {
                return Err(refused_function(
                    name,
                    format!("no rule converts {name} to a form other than NFC"),
                ));
            }
            match name {
                "normalize" => text(format!("nfc_normalize({})", s[0])),
                _ => Ok(typed(
                    format!("(nfc_normalize({x}) = {x})", x = s[0]),
                    T::Boolean,
                )),
            }
        }
        ("unistr", [x]) if all_text => match literal_text(x) {
            Some(value) if value.contains('\\') => Err(refused_function(
                name,
                "no rule decodes unistr escapes".to_owned(),
            )),
            Some(_) => text(s[0].clone()),
            None => text(raising(
                &[(
                    format!("strpos({}, '\\') > 0", s[0]),
                    quoted_text(UNREAD_UNISTR_ERROR),
                )],
                &s[0],
                "VARCHAR",
            )),
        },
        ("quote_ident", [x]) if is_text_like(x) => text(quote_ident(x, &s[0])),
        ("parse_ident", [x]) if is_text_like(x) => parse_ident(args, x, &s[0]),
        ("parse_ident", [x, _]) if is_text_like(x) => Err(refused_function(
            name,
            "no rule converts parse_ident's strict argument".to_owned(),
        )),
        ("to_ascii", [x]) if is_text_like(x) => text(match x.data_type {
            T::Null => "CAST(NULL AS VARCHAR)".to_owned(),
            _ => format!(
                "(CASE WHEN {} IS NOT NULL THEN CAST(error({}) AS VARCHAR) END)",
                s[0],
                rejected(ASCII_ENCODING_ERROR)
            ),
        }),
        ("to_ascii", [x, encoding]) if is_text_like(x) => to_ascii(x, &s[0], encoding),
        _ => Err(wrong(name, args)),
    }
}

/// An encoding's name as PostgreSQL looks it up: lower case, without anything but letters and digits.
fn encoding_name(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|letter| letter.to_ascii_lowercase())
        .collect()
}

/// `to_ascii` from a literal encoding it has a table for, each byte from 128 up becoming that table's character; a literal string folds.
fn to_ascii(x: &Emitted, sql: &str, encoding: &Emitted) -> Result<Emitted, Refusal> {
    let name: Option<String> = literal_text(encoding).map(encoding_name);
    let code = literal_integer(encoding);
    let Some((_, _, table)) = ASCII_TABLES.iter().find(|(names, number, _)| {
        name.as_deref().is_some_and(|name| names.contains(&name)) || code == Some(*number)
    }) else {
        return Err(refused_function(
            "to_ascii",
            "no rule converts to_ascii from an encoding other than a literal LATIN1, LATIN2, LATIN9 or WIN1250".to_owned(),
        ));
    };
    if let Some(value) = literal_text(x) {
        let ascii: String = value
            .bytes()
            .map(|byte| match byte {
                0..128 => char::from(byte),
                _ => char::from(table.as_bytes()[usize::from(byte - 128)]),
            })
            .collect();
        return Ok(Emitted {
            sql: quoted_text(&ascii),
            data_type: PostgresType::Text,
            literal: Some(Literal::Text(ascii)),
        });
    }
    Ok(typed(
        format!(
            "array_to_string(list_transform(regexp_extract_all(hex({sql}), '..'), lambda byte: CASE WHEN byte < '80' THEN chr(CAST('0x' || byte AS INTEGER)) ELSE substr({}, CAST('0x' || byte AS INTEGER) - 127, 1) END), '')",
            quoted_text(table)
        ),
        PostgresType::Text,
    ))
}

/// `text` as `quote_ident` shows it: as it is when a plain identifier and no quoted keyword, else in double quotes with each double quote doubled.
fn quoted_identifier(text: &str) -> String {
    let plain = text.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !QUOTED_KEYWORDS.contains(&text);
    match plain {
        true => text.to_owned(),
        false => format!("\"{}\"", text.replace('"', "\"\"")),
    }
}

/// `quote_ident(x)`, folded for a literal.
fn quote_ident(x: &Emitted, sql: &str) -> String {
    if let Some(value) = literal_text(x) {
        return quoted_text(&quoted_identifier(value));
    }
    let keywords: Vec<String> = QUOTED_KEYWORDS
        .iter()
        .map(|word| quoted_text(word))
        .collect();
    format!(
        "(CASE WHEN regexp_full_match({sql}, '{PLAIN_IDENTIFIER}') AND {sql} NOT IN ({}) \
         THEN {sql} ELSE '\"' || replace({sql}, '\"', '\"\"') || '\"' END)",
        keywords.join(", ")
    )
}

/// The parts of unquoted identifiers joined by dots, ASCII capitals made small; `None` for text that is not one.
fn plain_identifiers(text: &str) -> Option<Vec<String>> {
    text.split('.').map(plain_identifier).collect()
}

/// One unquoted identifier with the spaces around it, ASCII capitals made small; `None` when it is none.
fn plain_identifier(part: &str) -> Option<String> {
    let word = part.trim_matches(SCANNER_SPACES);
    let start = |c: char| c.is_ascii_alphabetic() || c == '_' || !c.is_ascii();
    let valid = word.starts_with(start)
        && word
            .chars()
            .all(|c| start(c) || c.is_ascii_digit() || c == '$');
    valid.then(|| word.to_ascii_lowercase())
}

/// `parse_ident(x)` of unquoted identifiers, raising as PostgreSQL does for text that is none; folded for a literal, and a column's double quote raises unread.
fn parse_ident(args: &[Emitted], x: &Emitted, sql: &str) -> Result<Emitted, Refusal> {
    if let Some(value) = literal_text(x) {
        if value.contains('"') {
            return Err(refused_function(
                "parse_ident",
                UNREAD_IDENTIFIER_ERROR.to_owned(),
            ));
        }
        let sql = match plain_identifiers(value) {
            Some(parts) => {
                let parts: Vec<String> = parts.iter().map(|part| quoted_text(part)).collect();
                format!("CAST([{}] AS VARCHAR[])", parts.join(", "))
            }
            None => format!(
                "CAST(error({}) AS VARCHAR[])",
                rejected(INVALID_IDENTIFIER_ERROR)
            ),
        };
        return Ok(typed(sql, PostgresType::TextArray));
    }
    let lower = ascii_case("w", ASCII_UPPER, ASCII_LOWER);
    let checks = [
        (
            format!("strpos({sql}, '\"') > 0"),
            quoted_text(UNREAD_IDENTIFIER_ERROR),
        ),
        (
            format!("NOT regexp_full_match({sql}, '{DOTTED_IDENTIFIERS}')"),
            rejected(INVALID_IDENTIFIER_ERROR),
        ),
    ];
    let body = format!(
        "list_transform(regexp_extract_all({sql}, '{IDENTIFIER_WORD}'), lambda w: {lower})"
    );
    Ok(typed(
        guarded(args, &checks, &body, "VARCHAR[]"),
        PostgresType::TextArray,
    ))
}

/// `initcap(x)`: in each run of ASCII letters and digits the first upper case and the rest lower, every other character kept.
fn initcap(x: &str) -> String {
    let first = ascii_case("left(w, 1)", ASCII_LOWER, ASCII_UPPER);
    let rest = ascii_case("substr(w, 2)", ASCII_UPPER, ASCII_LOWER);
    format!(
        "array_to_string(list_transform(regexp_extract_all({x}, '{INITCAP_WORDS}'), lambda w: {first} || {rest}), '')"
    )
}

/// `chr(n)`: raising for a negative `n`, and for zero, a surrogate or a number beyond Unicode, which PostgreSQL rejects as beyond its encoding.
fn chr(n: &Emitted) -> String {
    let x = &n.sql;
    let limit = quoted_text(CHARACTER_LIMIT_ERROR);
    let body = format!("chr({x})");
    let surrogate = FIRST_SURROGATE..=LAST_SURROGATE;
    let message = match literal_integer(n) {
        Some(value) if value < 0 => Some(rejected(CHARACTER_NUMBER_ERROR)),
        Some(value) if value == 0 || value > MAX_CODE_POINT || surrogate.contains(&value) => {
            Some(limit.clone())
        }
        Some(_) => return body,
        None => None,
    };
    if let Some(message) = message {
        return format!("CAST(error({message}) AS VARCHAR)");
    }
    raising(
        &[
            (format!("{x} < 0"), rejected(CHARACTER_NUMBER_ERROR)),
            (
                format!(
                    "{x} = 0 OR {x} > {MAX_CODE_POINT} OR {x} BETWEEN {FIRST_SURROGATE} AND {LAST_SURROGATE}"
                ),
                limit,
            ),
        ],
        &body,
        "VARCHAR",
    )
}

/// `lpad` and `rpad`: a space fill by default, an empty fill cutting `x` to `n`, raising beyond PostgreSQL's allocation limit.
fn pad(name: &str, args: &[Emitted], fill: Option<&Emitted>) -> String {
    let (x, n) = (text_sql(&args[0]), &args[1].sql);
    let cut = match literal_integer(&args[1]) {
        Some(value) => format!("left({x}, {})", value.max(0)),
        None => format!("left({x}, {})", at_least(n, 0)),
    };
    let over = !literal_integer(&args[1]).is_some_and(|value| value <= MAX_PADDED_LENGTH);
    let limit = |condition: String| match over {
        true => vec![(condition, quoted_text(LENGTH_LIMIT_ERROR))],
        false => Vec::new(),
    };
    match fill.map(|fill| (fill, literal_text(fill))) {
        None => strict(
            args,
            &limit(format!("{n} > {MAX_PADDED_LENGTH}")),
            &format!("{name}({x}, {n}, ' ')"),
            "VARCHAR",
        ),
        Some((_, Some(""))) => cut,
        Some((fill, Some(_))) => strict(
            args,
            &limit(format!("{n} > {MAX_PADDED_LENGTH}")),
            &format!("{name}({x}, {n}, {})", fill.sql),
            "VARCHAR",
        ),
        Some((fill, None)) => {
            let f = text_sql(fill);
            strict(
                args,
                &limit(format!("{n} > {MAX_PADDED_LENGTH} AND {f} <> ''")),
                &format!("(CASE WHEN {f} = '' THEN {cut} ELSE {name}({x}, {n}, {f}) END)"),
                "VARCHAR",
            )
        }
    }
}

/// `repeat(x, n)`, raising where the result passes PostgreSQL's allocation limit; a literal count of at most 1 cannot.
fn repeat(x: &str, n: &Emitted) -> String {
    let count = &n.sql;
    let body = format!("repeat({x}, {count})");
    match literal_integer(n) {
        Some(value) if value <= 1 => body,
        _ => raising(
            &[(
                format!("strlen({x}) * CAST({count} AS BIGINT) > {MAX_REPEATED_BYTES}"),
                quoted_text(LENGTH_LIMIT_ERROR),
            )],
            &body,
            "VARCHAR",
        ),
    }
}

/// `split_part(x, d, n)`: field 0 raising, an empty delimiter making `x` the one field, as PostgreSQL reads it.
fn split_part(args: &[Emitted], sql: &[String], n: &Emitted) -> String {
    let (x, d, field_number) = (&sql[0], &sql[1], &n.sql);
    let checks = match literal_integer(n) {
        Some(value) if value != 0 => Vec::new(),
        _ => vec![(
            format!("{field_number} = 0"),
            rejected(FIELD_POSITION_ERROR),
        )],
    };
    let whole = match literal_integer(n) {
        Some(1 | -1) => x.clone(),
        Some(_) => "''".to_owned(),
        None => format!("(CASE WHEN {field_number} IN (1, -1) THEN {x} ELSE '' END)"),
    };
    match literal_text(&args[1]) {
        Some("") => guarded(args, &checks, &whole, "VARCHAR"),
        Some(_) => strict(
            args,
            &checks,
            &format!("split_part({x}, {d}, {field_number})"),
            "VARCHAR",
        ),
        None => guarded(
            args,
            &checks,
            &format!(
                "(CASE WHEN {d} = '' THEN {whole} ELSE split_part({x}, {d}, {field_number}) END)"
            ),
            "VARCHAR",
        ),
    }
}

/// `substr(x, s [, n])`: positions before 1 counting against `n`, raising for a negative `n`.
fn substring(args: &[Emitted], x: &str, start: &Emitted, count: Option<&Emitted>) -> String {
    let s = &start.sql;
    let first = match literal_integer(start) {
        Some(value) => value.max(1).to_string(),
        None => at_least(s, 1),
    };
    let Some(count) = count else {
        return format!("substr({x}, {first})");
    };
    let n = &count.sql;
    let length = match (literal_integer(start), literal_integer(count)) {
        (Some(start), Some(length)) => (start + length - start.max(1)).max(0).to_string(),
        (Some(start), None) if start >= 1 => n.clone(),
        _ => at_least(&format!("CAST({s} AS BIGINT) + {n} - {first}"), 0),
    };
    let checks = match literal_integer(count) {
        Some(value) if value >= 0 => Vec::new(),
        _ => vec![(format!("{n} < 0"), rejected(NEGATIVE_SUBSTRING_ERROR))],
    };
    strict(
        args,
        &checks,
        &format!("substr({x}, {first}, {length})"),
        "VARCHAR",
    )
}

/// The arguments `concat` and `concat_ws` join: text, which keeps a `character(n)`'s padding as its output does, and integers.
fn concat_values(name: &str, values: &[Emitted]) -> Result<String, Refusal> {
    let sqls: Option<Vec<String>> = values
        .iter()
        .map(|value| {
            (is_text_like(value) || value.data_type.is_integral()).then(|| value.sql.clone())
        })
        .collect();
    sqls.map(|sqls| sqls.join(", ")).ok_or_else(|| {
        refused_function(
            name,
            format!(
                "no rule writes {} as PostgreSQL's output does",
                values
                    .iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
    })
}

/// `right(x, n)`: all of `x` for the least integer, whose negation PostgreSQL wraps to itself; folded for a literal `n`.
fn right(x: &str, n: &Emitted) -> String {
    let least = i64::from(i32::MIN);
    match literal_integer(n) {
        Some(value) if value == least => x.to_owned(),
        Some(_) => format!("right({x}, {})", n.sql),
        None => format!(
            "(CASE WHEN {n} = {least} THEN {x} ELSE right({x}, {n}) END)",
            n = n.sql
        ),
    }
}

/// `to_hex`, `to_oct` and `to_bin`: the bits of an `integer` or `bigint` in two's complement, folded for a literal.
fn radix(name: &str, n: &Emitted) -> String {
    let bigint = n.data_type == PostgresType::BigInt;
    if let Some(value) = literal_integer(n) {
        let bits = match bigint {
            true => value as u64,
            false => u64::from(value as i32 as u32),
        };
        let digits = match name {
            "to_hex" => format!("{bits:x}"),
            "to_oct" => format!("{bits:o}"),
            _ => format!("{bits:b}"),
        };
        return quoted_text(&digits);
    }
    let x = &n.sql;
    let unsigned = format!("CAST({x} AS BIGINT) & {INTEGER_BITS_MASK}");
    match (name, bigint) {
        ("to_hex", true) => format!("lower(hex({x}))"),
        ("to_hex", false) => format!("lower(hex({unsigned}))"),
        ("to_oct", true) => format!("format('{{:o}}', CAST({x} AS HUGEINT) & {BIGINT_BITS_MASK})"),
        ("to_oct", false) => format!("format('{{:o}}', {unsigned})"),
        (_, true) => format!("bin({x})"),
        (_, false) => format!("bin({unsigned})"),
    }
}

/// `format(f)` without arguments: `%%` as `%`, any other `%` raising, as every specifier wants an argument.
fn format_text(format: &Emitted, sql: &str) -> String {
    let message = rejected(FORMAT_ARGUMENTS_ERROR);
    match literal_text(format) {
        Some(text) if text.replace("%%", "").contains('%') => {
            format!("CAST(error({message}) AS VARCHAR)")
        }
        Some(text) => quoted_text(&text.replace("%%", "%")),
        None => raising(
            &[(
                format!("strpos(replace({sql}, '%%', ''), '%') > 0"),
                message,
            )],
            &format!("replace({sql}, '%%', '%')"),
            "VARCHAR",
        ),
    }
}

/// `x || y` where neither side is a bit string or `bytea`: text joined, an integer or `bytea` beside text written as its output.
pub(crate) fn text_concat(
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(STRING_FUNCTION_RULE);
    let piece = |value: &Emitted| match value.data_type {
        data_type if data_type.is_integral() => Some(format!("CAST({} AS VARCHAR)", value.sql)),
        PostgresType::Bytea => Some(format!("('\\x' || lower(hex({})))", value.sql)),
        _ => is_text_like(value).then(|| text_sql(value)),
    };
    match (
        is_text_like(left) || is_text_like(right),
        piece(left),
        piece(right),
    ) {
        (true, Some(a), Some(b)) => Ok(typed(format!("({a} || {b})"), PostgresType::Text)),
        (true, _, _)
            if ![left, right]
                .iter()
                .any(|value| value.data_type.element().is_some()) =>
        {
            Err(refused(
                "concat",
                format!(
                    "no rule converts || of {} and {}",
                    left.data_type.name(),
                    right.data_type.name()
                ),
            ))
        }
        _ => Err(outside(
            "concat",
            format!(
                "PostgreSQL has no || of {} and {}",
                left.data_type.name(),
                right.data_type.name()
            ),
        )),
    }
}

/// `x COLLATE "C"`, or a collation comparing as it does: the text itself, which DuckDB compares bytewise.
pub(crate) fn collate(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let collation = understood(
        payload,
        "collation",
        &["this", "collation", "double_quoted"],
    )?;
    let name = field(collation, "collation").as_str().unwrap_or_default();
    let value = expression(field(collation, "this"), site)?;
    if !C_COLLATIONS.contains(&name) {
        return Err(refused(
            "collation",
            format!("no rule converts the collation `{name}`"),
        ));
    }
    if !is_text_like(&value) {
        return Err(outside(
            "collation",
            format!("PostgreSQL collates no {}", value.data_type.name()),
        ));
    }
    let _rule = site.log.rule(STRING_FUNCTION_RULE);
    Ok(Emitted {
        literal: None,
        ..value
    })
}
