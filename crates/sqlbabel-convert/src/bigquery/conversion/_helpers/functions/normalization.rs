//! NORMALIZE, NORMALIZE_AND_CASEFOLD and CONTAINS_SUBSTR. DuckDB normalizes only to NFC, so NFC is DuckDB's, raising the `unicode_normalization` divergence for a character added since DuckDB's Unicode; every other form, and case folding, holds for ASCII text alone and raises the divergence for any other character.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{expression, is_null};
use crate::bigquery::conversion::_helpers::expressions::literals::boolean;
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::functions::case_sets::{FOLDED_INTO_ASCII, NFC_ADDED};
use crate::bigquery::conversion::_helpers::functions::strings::{character_class, in_ranges};
use crate::bigquery::conversion::_helpers::support::guards::{
    conditions, guarded, part, quoted_text, typed,
};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, identifier, node_kind, outside_function, refused_function, understood,
};
use crate::bigquery::conversion::constants::{STRING_RULE, UNICODE_NORMALIZATION_DIVERGENCE};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// The normalization forms BigQuery names, NFC first as its default.
const FORMS: [&str; 4] = ["NFC", "NFKC", "NFD", "NFKD"];

/// `NORMALIZE(x [, form])` or `NORMALIZE_AND_CASEFOLD(x [, form])`; `None` when `name` is neither.
pub(crate) fn normalize_call(
    name: &str,
    arguments: &[Value],
    safe: bool,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let casefold = match name {
        "NORMALIZE" => false,
        "NORMALIZE_AND_CASEFOLD" => true,
        "CONTAINS_SUBSTR" if !safe => return Some(contains_substr(arguments, site)),
        _ => return None,
    };
    if safe {
        return Some(Err(refused_function(
            name,
            "no rule converts it with the SAFE. prefix".to_owned(),
        )));
    }
    Some(normalized(name, casefold, arguments, site))
}

/// `CONTAINS_SUBSTR(x, 'search')` of STRING `x` and ASCII search text: BigQuery compares the two NFKC case folded, which for ASCII search text is DuckDB's lower, raising the `unicode_normalization` divergence where `x` holds a character that folds into ASCII text or composes with the one before it.
fn contains_substr(arguments: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let name = "CONTAINS_SUBSTR";
    let [value, search] = arguments else {
        return Err(outside_function(
            name,
            "no rule converts CONTAINS_SUBSTR with a JSON scope".to_owned(),
        ));
    };
    let x = expression(value, site)?;
    let search = expression(search, site)?;
    let Some(Constant::Text(text)) = &search.constant else {
        return Err(outside_function(
            name,
            "no rule converts CONTAINS_SUBSTR of search text known only as the query runs"
                .to_owned(),
        ));
    };
    if !text.is_ascii() || !matches!(x.data_type, BigqueryType::String | BigqueryType::Null) {
        return Err(outside_function(
            name,
            format!(
                "no rule converts CONTAINS_SUBSTR of {} and search text outside ASCII",
                x.data_type.name()
            ),
        ));
    }
    let _rule = site.log.rule(STRING_RULE);
    if is_null(&x) {
        return Ok(null_of(BigqueryType::Bool));
    }
    let folded = text.to_ascii_lowercase();
    if let Some(Constant::Text(value)) = &x.constant
        && value.is_ascii()
    {
        return Ok(boolean(value.to_ascii_lowercase().contains(&folded)));
    }
    let test = conditions(vec![part(
        &x,
        |constant| matches!(constant, Constant::Text(text) if text.chars().any(|character| in_ranges(character, FOLDED_INTO_ASCII))),
        format!(
            "regexp_matches({}, '{}')",
            x.sql,
            character_class(FOLDED_INTO_ASCII)
        ),
    )]);
    if test.is_some() {
        site.log
            .divergence(UNICODE_NORMALIZATION_DIVERGENCE, &format!("fn:{name}"));
    }
    let message = format!(
        "{UNICODE_NORMALIZATION_DIVERGENCE}: {name} of a character NFKC case folding turns into ASCII text"
    );
    Ok(guarded(
        vec![(test, &message)],
        format!("contains(lower({}), {})", x.sql, quoted_text(&folded)),
        BigqueryType::Bool,
        false,
    ))
}

fn normalized(
    name: &str,
    casefold: bool,
    arguments: &[Value],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let (value, form) = match arguments {
        [value] => (value, FORMS[0].to_owned()),
        [value, form] => (value, form_name(name, form)?),
        _ => {
            return Err(outside_function(
                name,
                format!("{name} takes a value and a normalization form"),
            ));
        }
    };
    let x = expression(value, site)?;
    if !matches!(x.data_type, BigqueryType::String | BigqueryType::Null) {
        return Err(outside_function(
            name,
            format!("no rule converts {name} of {}", x.data_type.name()),
        ));
    }
    let _rule = site.log.rule(STRING_RULE);
    if is_null(&x) {
        return Ok(null_of(BigqueryType::String));
    }
    let nfc = form == FORMS[0] && !casefold;
    let (result, message, test) = match nfc {
        true => (
            format!("nfc_normalize({})", x.sql),
            format!(
                "{UNICODE_NORMALIZATION_DIVERGENCE}: {name} of a character added since DuckDB's Unicode"
            ),
            part(
                &x,
                |constant| matches!(constant, Constant::Text(text) if text.chars().any(|character| in_ranges(character, NFC_ADDED))),
                format!(
                    "regexp_matches({}, '{}')",
                    x.sql,
                    character_class(NFC_ADDED)
                ),
            ),
        ),
        false => (
            match casefold {
                true => format!("lower({})", x.sql),
                false => x.sql.clone(),
            },
            format!(
                "{UNICODE_NORMALIZATION_DIVERGENCE}: {name} {form} of a character outside ASCII"
            ),
            part(
                &x,
                |constant| matches!(constant, Constant::Text(text) if !text.is_ascii()),
                format!("regexp_matches({}, '[^\\x00-\\x7f]')", x.sql),
            ),
        ),
    };
    let test = conditions(vec![test]);
    if test.is_some() {
        site.log
            .divergence(UNICODE_NORMALIZATION_DIVERGENCE, &format!("fn:{name}"));
    }
    if let Some(Constant::Text(text)) = &x.constant
        && text.is_ascii()
    {
        let text = match casefold {
            true => text.to_ascii_lowercase(),
            false => text.clone(),
        };
        return Ok(Emitted {
            constant: Some(Constant::Text(text.clone())),
            ..typed(quoted_text(&text), BigqueryType::String)
        });
    }
    Ok(guarded(
        vec![(test, &message)],
        result,
        BigqueryType::String,
        false,
    ))
}

/// The normalization form an argument names, written as a bare name.
fn form_name(name: &str, form: &Value) -> Result<String, Refusal> {
    let named = match node_kind(form) {
        Some(("column", column)) => {
            let column = understood(column, "column", &["name", "table"])?;
            match field(column, "table").is_null() {
                true => Some(identifier(field(column, "name"))?.to_ascii_uppercase()),
                false => None,
            }
        }
        _ => None,
    };
    named
        .filter(|form| FORMS.contains(&form.as_str()))
        .ok_or_else(|| {
            outside_function(
                name,
                "the normalization form is one of NFC, NFKC, NFD and NFKD".to_owned(),
            )
        })
}
