//! `convert_from`, `convert_to` and `convert` between text and the bytes of UTF8 or LATIN1, PostgreSQL's checks written out; any other encoding raises unread.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::rejected;
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::expressions::strings::{
    is_text_like, literal_text, text_sql,
};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::postgres::conversion::constants::{
    BYTEA_RULE, ENCODING_FUNCTIONS, INVALID_BYTES_ERROR, LATIN1_NAMES, UNMAPPED_CHARACTER_ERROR,
    UNREAD_ENCODING_ERROR, UTF8_NAMES,
};
use crate::postgres::conversion::models::{Emitted, PostgresType};

/// An encoding a rule reads.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Coding {
    Utf8,
    Latin1,
}

/// Which encoding an argument names: known now for a literal, else read from the column at run time.
#[derive(Clone)]
enum Named {
    Known(Coding),
    Column(String),
}

/// `convert_from(bytes, encoding)`, `convert_to(text, encoding)` or `convert(bytes, from, to)`; `None` for another name.
pub(crate) fn encoding_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    if !ENCODING_FUNCTIONS.contains(&name) {
        return None;
    }
    let _rule = site.log.rule(BYTEA_RULE);
    Some(encoding_call(name, args))
}

/// One encoding function of its converted arguments.
fn encoding_call(name: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    use PostgresType as T;
    let bytes = |value: &Emitted| matches!(value.data_type, T::Bytea | T::Null);
    let wrong = || {
        outside_function(
            name,
            format!(
                "PostgreSQL has no {name} of {}",
                args.iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
    };
    if args.iter().any(|value| value.data_type == T::Null) {
        let data_type = match name {
            "convert_from" => T::Text,
            _ => T::Bytea,
        };
        return Ok(typed(
            format!("CAST(NULL AS {})", data_type.duckdb_name()),
            data_type,
        ));
    }
    match (name, args) {
        ("convert_from", [b, e]) if bytes(b) && is_text_like(e) => {
            let coding = named(name, e)?;
            Ok(typed(
                guard(&[b, e], &[&coding], &decoded(&b.sql, &coding)),
                T::Text,
            ))
        }
        ("convert_to", [x, e]) if is_text_like(x) && is_text_like(e) => {
            let coding = named(name, e)?;
            Ok(typed(
                guard(&[x, e], &[&coding], &encoded(&text_sql(x), &coding)),
                T::Bytea,
            ))
        }
        ("convert", [b, from, to]) if bytes(b) && is_text_like(from) && is_text_like(to) => {
            let (source, target) = (named(name, from)?, named(name, to)?);
            let body = format!(
                "list_apply([{}], lambda t: {})[1]",
                decoded(&b.sql, &source),
                encoded("t", &target)
            );
            Ok(typed(
                guard(&[b, from, to], &[&source, &target], &body),
                T::Bytea,
            ))
        }
        _ => Err(wrong()),
    }
}

/// The encoding a name argument gives, as PostgreSQL's lookup reads it: case and every character but letters and digits ignored. A literal naming another encoding is refused.
fn named(name: &str, value: &Emitted) -> Result<Named, Refusal> {
    let Some(text) = literal_text(value) else {
        return Ok(Named::Column(text_sql(value)));
    };
    let cleaned: String = text
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    match cleaned.as_str() {
        known if UTF8_NAMES.contains(&known) => Ok(Named::Known(Coding::Utf8)),
        known if LATIN1_NAMES.contains(&known) => Ok(Named::Known(Coding::Latin1)),
        _ => Err(refused_function(
            name,
            format!("no rule converts the encoding {text:?}, only UTF8 and LATIN1"),
        )),
    }
}

/// The SQL test of a name a column holds: whether it names `coding`.
fn names(sql: &str, coding: Coding) -> String {
    let listed = match coding {
        Coding::Utf8 => UTF8_NAMES,
        Coding::Latin1 => LATIN1_NAMES,
    };
    let listed: Vec<String> = listed.iter().map(|known| quoted_text(known)).collect();
    format!(
        "lower(regexp_replace({sql}, '[^A-Za-z0-9]', '', 'g')) IN ({})",
        listed.join(", ")
    )
}

/// `body` NULL where an argument is, and raising unread where a column names an encoding no rule reads, before any byte is read, as PostgreSQL looks the names up first.
fn guard(args: &[&Emitted], codings: &[&Named], body: &str) -> String {
    let nulls: Vec<String> = args
        .iter()
        .filter(|value| value.literal.is_none())
        .map(|value| format!("{} IS NULL", value.sql))
        .collect();
    let unread: Vec<String> = codings
        .iter()
        .filter_map(|coding| match coding {
            Named::Column(sql) => Some(format!(
                "NOT ({} OR {})",
                names(sql, Coding::Utf8),
                names(sql, Coding::Latin1)
            )),
            Named::Known(_) => None,
        })
        .collect();
    let mut whens: Vec<String> = Vec::new();
    if !nulls.is_empty() {
        whens.push(format!("WHEN {} THEN NULL", nulls.join(" OR ")));
    }
    if !unread.is_empty() {
        whens.push(format!(
            "WHEN {} THEN error({})",
            unread.join(" OR "),
            quoted_text(UNREAD_ENCODING_ERROR)
        ));
    }
    match whens.is_empty() {
        true => body.to_owned(),
        false => format!("(CASE {} ELSE {body} END)", whens.join(" ")),
    }
}

/// Bytes read as text in `coding`: a zero byte, which no text holds, and bytes UTF8 does not read raise as PostgreSQL's check does; LATIN1 maps each byte to its code point.
fn decoded(b: &str, coding: &Named) -> String {
    let invalid = format!("error({})", rejected(INVALID_BYTES_ERROR));
    let pairs = format!("regexp_extract_all(hex({b}), '..')");
    let utf8 = format!("CASE WHEN try(decode({b})) IS NULL THEN {invalid} ELSE decode({b}) END");
    let latin1 = format!(
        "array_to_string(list_transform({pairs}, lambda h: chr(CAST('0x' || h AS INTEGER))), '')"
    );
    let read = match coding {
        Named::Known(Coding::Utf8) => utf8,
        Named::Known(Coding::Latin1) => latin1,
        Named::Column(sql) => format!(
            "CASE WHEN {} THEN {utf8} ELSE {latin1} END",
            names(sql, Coding::Utf8)
        ),
    };
    format!("(CASE WHEN list_contains({pairs}, '00') THEN {invalid} ELSE {read} END)")
}

/// Text written as bytes in `coding`: UTF8 as DuckDB holds it; LATIN1 each character's code point as one byte, raising for a character above U+00FF.
fn encoded(x: &str, coding: &Named) -> String {
    let utf8 = format!("encode({x})");
    let latin1 = format!(
        "CASE WHEN regexp_matches({x}, '[^\\x01-\\xff]') THEN error({}) WHEN {x} = '' THEN CAST('' AS BLOB) \
         ELSE unhex(array_to_string(list_transform(string_split({x}, ''), lambda c: printf('%02x', unicode(c))), '')) END",
        rejected(UNMAPPED_CHARACTER_ERROR)
    );
    match coding {
        Named::Known(Coding::Utf8) => utf8,
        Named::Known(Coding::Latin1) => format!("({latin1})"),
        Named::Column(sql) => format!(
            "(CASE WHEN {} THEN {utf8} ELSE {latin1} END)",
            names(sql, Coding::Utf8)
        ),
    }
}
