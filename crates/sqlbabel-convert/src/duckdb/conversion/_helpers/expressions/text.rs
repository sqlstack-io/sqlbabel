//! Text and BLOB functions: DuckDB's string functions written as BigQuery computes them alike.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::casts::converted;
use crate::duckdb::conversion::_helpers::expressions::dispatch::constant;
use crate::duckdb::conversion::_helpers::expressions::formatting::formatting_function;
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::patterns::pattern_function;
use crate::duckdb::conversion::_helpers::expressions::strings::string_function;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::duckdb::conversion::constants::{
    CASE_MAPPING_DIVERGENCE, CASE_RAISE_DIVERGENCE, LOWER_DIFFERS, LOWERCASE_ERROR,
    NORMALIZATION_ADDED, TEXT_RULE, UNICODE_NORMALIZATION_DIVERGENCE, UNICODE_NORMALIZATION_ERROR,
    UPPER_DIFFERS, UPPERCASE_ERROR,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// The text function `name` of converted arguments; `None` when `name` is no text function.
pub(crate) fn text_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let converted = match name {
        "length" | "char_length" | "character_length" | "len" => {
            unary((name, args), DuckdbType::BIGINT, site, |x| {
                (format!("LENGTH({})", x.sql), true)
            })
        }
        "strlen" => unary((name, args), DuckdbType::BIGINT, site, |x| {
            (format!("BYTE_LENGTH({})", x.sql), true)
        }),
        "bit_length" => unary((name, args), DuckdbType::BIGINT, site, |x| {
            (format!("BYTE_LENGTH({}) * 8", x.sql), false)
        }),
        "octet_length" => blob_unary(name, args, DuckdbType::BIGINT, |x| {
            format!("BYTE_LENGTH({x})")
        }),
        "lower" | "lcase" => case_mapped(name, args, false, site),
        "upper" | "ucase" => case_mapped(name, args, true, site),
        "ascii" => unary((name, args), DuckdbType::INTEGER, site, |x| {
            (format!("UNICODE({})", x.sql), true)
        }),
        "nfc_normalize" | "strip_accents" => normalized(name, args, site),
        "unicode" | "ord" => unary((name, args), DuckdbType::INTEGER, site, |x| {
            (
                format!("IF({0} = '', -1, UNICODE({1}))", x.operand(), x.sql),
                true,
            )
        }),
        _ => {
            return string_function(name, args, site)
                .or_else(|| pattern_function(name, args, site))
                .or_else(|| formatting_function(name, args, site));
        }
    };
    Some(converted)
}

/// A function of one VARCHAR, as `sql` writes it of the argument; NULL of NULL.
fn unary(
    (name, args): (&str, &[Emitted]),
    result: DuckdbType,
    site: Site<'_>,
    sql: impl Fn(&Emitted) -> (String, bool),
) -> Result<Emitted, Refusal> {
    let [x] = args else {
        return Err(arity(name, args.len()));
    };
    let _rule = site.log.rule(TEXT_RULE);
    let x = text(name, x, site)?;
    if let Some(Constant::Null) = x.constant {
        return Ok(constant(Constant::Null, result));
    }
    let (sql, atomic) = sql(&x);
    Ok(computed(sql, result, atomic))
}

/// A function of one BLOB, as `sql` writes it of the argument.
fn blob_unary(
    name: &str,
    args: &[Emitted],
    result: DuckdbType,
    sql: impl Fn(&str) -> String,
) -> Result<Emitted, Refusal> {
    let [x] = args else {
        return Err(arity(name, args.len()));
    };
    match x.data_type {
        DuckdbType::Null => Ok(constant(Constant::Null, result)),
        DuckdbType::Blob => Ok(computed(sql(&x.sql), result, false)),
        other => Err(outside_function(
            name,
            format!("no rule converts {name} of a {}", other.name()),
        )),
    }
}

/// `lower` or `upper`, raising where DuckDB and BigQuery map a character's case differently.
pub(crate) fn case_mapped(
    name: &str,
    args: &[Emitted],
    upper: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [x] = args else {
        return Err(arity(name, args.len()));
    };
    let _rule = site.log.rule(TEXT_RULE);
    let x = text(name, x, site)?;
    let (function, differs, message) = match upper {
        true => ("UPPER", UPPER_DIFFERS, UPPERCASE_ERROR),
        false => ("LOWER", LOWER_DIFFERS, LOWERCASE_ERROR),
    };
    let raise = format!("ERROR({})", string_literal(message));
    match &x.constant {
        Some(Constant::Null) => return Ok(x),
        Some(Constant::Text(value)) if !holds_any(value, differs) => {
            return Ok(computed(
                format!("{function}({})", x.sql),
                x.data_type,
                true,
            ));
        }
        _ if site.options.case_mapping => {
            site.log.divergence(CASE_MAPPING_DIVERGENCE, name);
            return Ok(computed(
                format!("{function}({})", x.sql),
                DuckdbType::Varchar,
                true,
            ));
        }
        Some(_) => {
            site.log.divergence(CASE_RAISE_DIVERGENCE, name);
            return Ok(computed(raise, DuckdbType::Varchar, true));
        }
        None => {}
    }
    site.log.divergence(CASE_RAISE_DIVERGENCE, name);
    Ok(computed(
        format!(
            "IF(REGEXP_CONTAINS({0}, r'[{1}]'), {raise}, {function}({0}))",
            x.sql,
            class(differs)
        ),
        DuckdbType::Varchar,
        true,
    ))
}

/// `nfc_normalize(x)` as BigQuery's NFC, and `strip_accents(x)` as NFC of NFD less every mark, which DuckDB's 15.1 tables compute alike; raising where the text holds a character Unicode added since, which DuckDB leaves alone. ASCII text is its own result.
fn normalized(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x] = args else {
        return Err(arity(name, args.len()));
    };
    let _rule = site.log.rule(TEXT_RULE);
    let x = text(name, x, site)?;
    let function = match name {
        "nfc_normalize" => format!("NORMALIZE({}, NFC)", x.sql),
        _ => format!(
            "NORMALIZE(REGEXP_REPLACE(NORMALIZE({}, NFD), r'\\pM', ''), NFC)",
            x.sql
        ),
    };
    let raise = format!("ERROR({})", string_literal(UNICODE_NORMALIZATION_ERROR));
    match &x.constant {
        Some(Constant::Null) => return Ok(x),
        Some(Constant::Text(value)) if value.is_ascii() => return Ok(x),
        Some(Constant::Text(value)) if !holds_any(value, NORMALIZATION_ADDED) => {
            return Ok(computed(function, DuckdbType::Varchar, true));
        }
        Some(_) => {
            site.log.divergence(UNICODE_NORMALIZATION_DIVERGENCE, name);
            return Ok(computed(raise, DuckdbType::Varchar, true));
        }
        None => {}
    }
    site.log.divergence(UNICODE_NORMALIZATION_DIVERGENCE, name);
    Ok(computed(
        format!(
            "IF(REGEXP_CONTAINS({0}, r'[{1}]'), {raise}, {function})",
            x.sql,
            class(NORMALIZATION_ADDED)
        ),
        DuckdbType::Varchar,
        true,
    ))
}

/// The regex class matching the code point ranges.
fn class(ranges: &[(u32, u32)]) -> String {
    ranges
        .iter()
        .map(|(low, high)| match low == high {
            true => format!("\\x{{{low:x}}}"),
            false => format!("\\x{{{low:x}}}-\\x{{{high:x}}}"),
        })
        .collect()
}

/// Whether `value` holds a character in the code point ranges.
fn holds_any(value: &str, ranges: &[(u32, u32)]) -> bool {
    value.chars().any(|character| in_ranges(character, ranges))
}

/// Whether `character` is in one of the code point ranges.
fn in_ranges(character: char, ranges: &[(u32, u32)]) -> bool {
    let point = u32::from(character);
    ranges
        .iter()
        .any(|(low, high)| (*low..=*high).contains(&point))
}

/// The argument as a VARCHAR: a VARCHAR or NULL as it is, any other type cast as DuckDB casts it.
pub(crate) fn text(name: &str, x: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    match x.data_type {
        DuckdbType::Varchar => Ok(x.clone()),
        DuckdbType::Null => Ok(constant(Constant::Null, DuckdbType::Varchar)),
        DuckdbType::Blob => Err(outside_function(
            name,
            "no rule reads a BLOB where DuckDB's text function takes a VARCHAR".to_owned(),
        )),
        _ => converted(x.clone(), DuckdbType::Varchar, false, site),
    }
}

pub(crate) fn arity(name: &str, count: usize) -> Refusal {
    refused_function(
        name,
        format!("no rule converts {name} with {count} arguments"),
    )
}
