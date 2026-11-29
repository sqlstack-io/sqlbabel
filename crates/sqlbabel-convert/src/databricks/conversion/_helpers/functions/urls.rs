//! `PARSE_URL` as Spark reads a URL with java.net.URI: absolute server-based URLs in its common shape, raising for any other.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::databricks::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::constants::{
    URL_INVALID_ERROR, URL_INVALID_TEXT, URL_KEY_TEXT, URL_SHAPE, URL_SHAPE_ERROR,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted};

/// The rewrite of the URL function `name`, `None` when none handles it.
pub(crate) fn url_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "PARSE_URL" => parse_url,
        _ => return None,
    };
    Some(rewrite)
}

/// `PARSE_URL(url, part [, key])`: NULL for any NULL argument; a character or escape java.net.URI rejects raises INVALID_URL; the empty URL is an empty path; an absolute URL with a host name or IPv4 address gives its raw parts and a query key's first value as Spark's `(&|^)key=([^&]*)` finds it; any other URL raises loudly.
fn parse_url(values: &[Emitted]) -> Option<Emitted> {
    let (url, part, key) = match values {
        [url, part] => (url, part, None),
        [url, part, key] => (url, part, Some(key)),
        _ => return None,
    };
    let strings = values
        .iter()
        .all(|value| value.data_type == DatabricksType::String);
    if !strings {
        return None;
    }
    let (u, p) = (&url.sql, &part.sql);
    let shape = quoted_text(URL_SHAPE);
    let before = format!("split_part({u}, '#', 1)");
    let query = format!(
        "(CASE WHEN contains({before}, '?') THEN substr({before}, strpos({before}, '?') + 1) END)"
    );
    let path = format!("regexp_extract({u}, {shape}, 5)");
    let authority = format!("regexp_extract({u}, '^[^:]*://([^/?#]*)', 1)");
    let parts = [
        ("HOST", format!("regexp_extract({u}, {shape}, 3)")),
        ("PATH", path.clone()),
        ("QUERY", query.clone()),
        (
            "REF",
            format!("(CASE WHEN contains({u}, '#') THEN substr({u}, strpos({u}, '#') + 1) END)"),
        ),
        ("PROTOCOL", format!("regexp_extract({u}, {shape}, 1)")),
        ("FILE", format!("{path} || coalesce('?' || {query}, '')")),
        ("AUTHORITY", authority.clone()),
        (
            "USERINFO",
            format!(
                "(CASE WHEN contains({authority}, '@') THEN split_part({authority}, '@', 1) END)"
            ),
        ),
    ];
    let mut chosen: Vec<String> = parts
        .iter()
        .map(|(name, sql)| format!("WHEN {p} = '{name}' THEN {sql}"))
        .collect();
    let mut nulls = vec![format!("{u} IS NULL"), format!("{p} IS NULL")];
    if let Some(key) = key {
        let k = &key.sql;
        nulls.push(format!("{k} IS NULL"));
        let pattern = format!("'(&|^)' || {k} || '=([^&]*)'");
        chosen = vec![format!(
            "WHEN {p} <> 'QUERY' OR {query} IS NULL THEN NULL \
             WHEN NOT regexp_full_match({k}, '{URL_KEY_TEXT}') THEN CAST(error('{URL_SHAPE_ERROR}') AS VARCHAR) \
             WHEN regexp_matches({query}, {pattern}) THEN regexp_extract({query}, {pattern}, 2)"
        )];
    }
    let empty = match key {
        Some(_) => "NULL".to_owned(),
        None => format!("CASE WHEN {p} IN ('PATH', 'FILE') THEN '' END"),
    };
    Some(typed(
        format!(
            "(CASE WHEN {nulls} THEN NULL \
             WHEN regexp_matches({u}, {invalid}) THEN CAST(error('{ARGUMENT_REJECTED}: {URL_INVALID_ERROR}') AS VARCHAR) \
             WHEN {u} = '' THEN {empty} \
             WHEN NOT regexp_full_match({u}, {shape}) THEN CAST(error('{URL_SHAPE_ERROR}') AS VARCHAR) \
             {chosen} END)",
            nulls = nulls.join(" OR "),
            invalid = quoted_text(URL_INVALID_TEXT),
            chosen = chosen.join(" "),
        ),
        DatabricksType::String,
    ))
}
