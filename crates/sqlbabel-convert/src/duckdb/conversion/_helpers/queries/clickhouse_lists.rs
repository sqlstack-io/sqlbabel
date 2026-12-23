//! DuckDB functions returning a list, over a ClickHouse input. ClickHouse has no NULL array and its splits take no Nullable text, so every text argument must be known and not NULL, and reads through assumeNotNull.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, literal, typed, unsupported,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_text::{
    known_text, pattern, quoted_text,
};
use crate::duckdb::conversion::constants::LIST_LENGTH_LIMIT;
use crate::duckdb::conversion::models::{Constant, DuckdbType, Element};

/// Refuse a call any of whose known arguments is NULL, whose list DuckDB returns as NULL where ClickHouse has none, and give each argument's known values.
fn present(
    nodes: &[Value],
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Vec<Vec<Constant>>, Refusal> {
    let mut known: Vec<Vec<Constant>> = Vec::with_capacity(nodes.len());
    for node in nodes {
        let values = input.values(node, log)?;
        if values.iter().any(|value| matches!(value, Constant::Null)) {
            return Err(unsupported("NULL list"));
        }
        known.push(values);
    }
    Ok(known)
}

/// Whether a known pattern can match empty text, where DuckDB and ClickHouse list different empty matches.
fn matches_empty(regex: &str) -> bool {
    regex_syntax::parse(regex).map_or(true, |hir| hir.properties().minimum_len() == Some(0))
}

/// Whether every group of a known pattern, its flags aside, takes part in every match, so none is unmatched, which DuckDB lists as NULL and ClickHouse as empty text.
fn groups_always_match(regex: &str) -> bool {
    !regex.contains(['?', '*', '|']) && !regex.contains("{0")
}

/// A known integer literal argument.
fn known_group(node: &Value, log: &ProvenanceLog) -> Result<usize, Refusal> {
    match literal(node, log)?.constant {
        Some(Constant::Int(n)) => usize::try_from(n).map_err(|_| unsupported("group")),
        _ => Err(unsupported("group")),
    }
}

/// DuckDB's text splits and regular-expression extractions, which return a list of text; `None` for any other call.
pub(crate) fn list_call(
    name: &str,
    (args, nodes): (&[(String, DuckdbType)], &[Value]),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let text = DuckdbType::Varchar;
    let texts = Element::of(text)
        .map(DuckdbType::List)
        .ok_or_else(|| unsupported(name))?;
    let all_text = args.iter().take(2).all(|(_, ty)| *ty == text);
    let sql = match (name, args, nodes) {
        (
            "string_split" | "str_split" | "string_to_array" | "split",
            [(s, _), _],
            [_, separator],
        ) if all_text => {
            let known = present(nodes, input, log)?;
            let separator = known_text(separator, log)?;
            if separator.is_empty()
                && known[0]
                    .iter()
                    .any(|value| !matches!(value, Constant::Text(t) if t.is_ascii()))
            {
                return Err(unsupported("split into characters"));
            }
            format!(
                "splitByString({}, assumeNotNull({s}))",
                quoted_text(&separator)
            )
        }
        (
            "string_split_regex" | "str_split_regex" | "regexp_split_to_array",
            [(s, _), _, rest @ ..],
            [_, p, options @ ..],
        ) if all_text && rest.len() <= 1 => {
            present(&nodes[..1], input, log)?;
            let options = options
                .first()
                .map(|node| known_text(node, log))
                .transpose()?;
            let regex = pattern(p, options.as_deref(), log)?;
            if matches_empty(&regex) {
                return Err(unsupported("empty match"));
            }
            format!("splitByRegexp({}, assumeNotNull({s}))", quoted_text(&regex))
        }
        ("regexp_extract_all", [(s, _), _, rest @ ..], [_, p, more @ ..])
            if all_text && rest.get(2).is_none() =>
        {
            present(&nodes[..1], input, log)?;
            let group = more
                .first()
                .map(|node| known_group(node, log))
                .transpose()?
                .unwrap_or(0);
            let options = more.get(1).map(|node| known_text(node, log)).transpose()?;
            let regex = pattern(p, options.as_deref(), log)?;
            if matches_empty(&regex) {
                return Err(unsupported("empty match"));
            }
            let groups = regex_syntax::parse(&regex)
                .map(|hir| hir.properties().explicit_captures_len())
                .map_err(|_| unsupported("regular expression"))?;
            let (flags, body) = regex.split_at(regex.find(')').map_or(0, |i| i + 1));
            if group > groups || (group > 0 && !groups_always_match(body)) {
                return Err(unsupported("regexp_extract_all group"));
            }
            format!(
                "extractAllGroupsHorizontal(assumeNotNull({s}), {})[{}]",
                quoted_text(&format!("{flags}({body})")),
                group + 1
            )
        }
        _ => return list_to_list(name, (args, nodes), log),
    };
    Ok(Some((sql, texts)))
}

/// A known positive integer literal argument, such as a slice bound.
fn known_count(node: &Value, log: &ProvenanceLog) -> Result<i128, Refusal> {
    match literal(node, log)?.constant {
        Some(Constant::Int(n)) if (1..=LIST_LENGTH_LIMIT).contains(&n) => Ok(n),
        _ => Err(unsupported("list bound")),
    }
}

/// DuckDB's functions from lists to a list of the same element type: concatenation, appending and prepending an element, reversal, removal of the last or first element, slices with known positive bounds, resizing with NULL or a known fill, and sorts of integers and text, which both engines order alike with NULLs last; `None` for any other call.
fn list_to_list(
    name: &str,
    (args, nodes): (&[(String, DuckdbType)], &[Value]),
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some((_, ty @ DuckdbType::List(element))) = args
        .iter()
        .find(|(_, ty)| matches!(ty, DuckdbType::List(_)))
    else {
        return Ok(None);
    };
    let ty = *ty;
    let item = element.get();
    let sortable = matches!(item, DuckdbType::Signed { .. } | DuckdbType::Varchar);
    let sql = match (name, args) {
        ("list_concat" | "list_cat" | "array_concat" | "array_cat", [(a, p), (b, q)])
            if *p == ty && *q == ty =>
        {
            format!("arrayConcat({a}, {b})")
        }
        ("list_append" | "array_append" | "array_push_back", [(a, p), (e, q)])
            if *p == ty && *q == item =>
        {
            format!("arrayPushBack({a}, {e})")
        }
        ("list_prepend" | "array_prepend", [(e, q), (a, p)]) if *p == ty && *q == item => {
            format!("arrayPushFront({a}, {e})")
        }
        ("array_push_front", [(a, p), (e, q)]) if *p == ty && *q == item => {
            format!("arrayPushFront({a}, {e})")
        }
        ("list_reverse" | "array_reverse", [(a, _)]) => format!("arrayReverse({a})"),
        ("array_pop_back", [(a, _)]) => format!("arrayPopBack({a})"),
        ("array_pop_front", [(a, _)]) => format!("arrayPopFront({a})"),
        ("list_sort" | "array_sort", [(a, _)]) if sortable => format!("arraySort({a})"),
        ("list_reverse_sort" | "array_reverse_sort", [(a, _)]) if sortable => {
            format!("arrayReverseSort({a})")
        }
        ("list_slice" | "array_slice", [(a, _), _, _]) => {
            let (begin, end) = (known_count(&nodes[1], log)?, known_count(&nodes[2], log)?);
            if end < begin {
                return Err(unsupported("list bound"));
            }
            format!("arraySlice({a}, {begin}, {})", end - begin + 1)
        }
        ("list_resize" | "array_resize", [(a, _), _, rest @ ..]) => {
            let size = known_count(&nodes[1], log)?;
            match rest {
                [] => format!("arrayResize({a}, {size}, NULL)"),
                [(fill, q)] if *q == item => format!("arrayResize({a}, {size}, {fill})"),
                _ => return Err(unsupported(name)),
            }
        }
        _ => return Ok(None),
    };
    Ok(Some((typed(&sql, ty)?, ty)))
}
