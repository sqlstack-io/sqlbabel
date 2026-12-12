//! COLLATE. A collation changes only how BigQuery compares, groups and orders a STRING, never its value, so `COLLATE(x, '')`, which names the binary collation every STRING has, is `x`, and `COLLATE(x, 'und:ci')` is `x` only as a result column no comparison, grouping or ordering reads.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{expression, is_null};
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{node_kind, outside_function};
use crate::bigquery::conversion::constants::STRING_RULE;
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// The collations BigQuery names: binary, then Unicode's root collation ignoring case.
const COLLATIONS: [&str; 2] = ["", "und:ci"];

/// `COLLATE(x, collation)`; with `result`, a result column whose value no comparison, grouping or ordering reads.
pub(crate) fn collate(
    arguments: &[Value],
    safe: bool,
    result: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let name = "COLLATE";
    if safe {
        return Err(outside_function(
            name,
            "no rule converts it with the SAFE. prefix".to_owned(),
        ));
    }
    let [value, collation] = arguments else {
        return Err(outside_function(
            name,
            "COLLATE takes a value and a collation".to_owned(),
        ));
    };
    let x = expression(value, site)?;
    let collation = expression(collation, site)?;
    let Some(Constant::Text(collation)) = &collation.constant else {
        return Err(outside_function(
            name,
            "the collation is a STRING literal".to_owned(),
        ));
    };
    if !COLLATIONS.contains(&collation.as_str())
        || !matches!(x.data_type, BigqueryType::String | BigqueryType::Null)
    {
        return Err(outside_function(
            name,
            format!(
                "no rule converts COLLATE of {} to the collation '{collation}'",
                x.data_type.name()
            ),
        ));
    }
    if !collation.is_empty() && !result {
        return Err(outside_function(
            name,
            format!(
                "no rule converts the collation '{collation}' where a comparison, grouping or ordering may read it; only a result column's value converts"
            ),
        ));
    }
    let _rule = site.log.rule(STRING_RULE);
    match is_null(&x) {
        true => Ok(null_of(BigqueryType::String)),
        false => Ok(x),
    }
}

/// The arguments of a select item that is `COLLATE(...)` under an alias, unqualified and without SAFE.
pub(crate) fn collated_item(item: &Value) -> Option<&[Value]> {
    let Some(("alias", alias)) = node_kind(item) else {
        return None;
    };
    let Some(("function", function)) = node_kind(alias.get("this")?) else {
        return None;
    };
    let unqualified = function
        .get("qualified_name")
        .and_then(Value::as_array)
        .is_none_or(Vec::is_empty);
    let named = function
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|name| name.eq_ignore_ascii_case("COLLATE"));
    match unqualified && named {
        true => function
            .get("args")
            .and_then(Value::as_array)
            .map(Vec::as_slice),
        false => None,
    }
}
