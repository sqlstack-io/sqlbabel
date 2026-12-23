//! DuckDB functions returning a list, over a ClickHouse input. ClickHouse has no NULL array, so every argument of each call must be known and not NULL.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{Input, literal, unsupported};
use crate::duckdb::conversion::_helpers::queries::clickhouse_text::{
    known_text, pattern, quoted_text,
};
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

/// Whether every group of a known pattern takes part in every match, so none is unmatched, which DuckDB lists as NULL and ClickHouse as empty text.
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
            format!("splitByString({}, {s})", quoted_text(&separator))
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
            format!("splitByRegexp({}, {s})", quoted_text(&regex))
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
            if group > groups || (group > 0 && !groups_always_match(&regex)) {
                return Err(unsupported("regexp_extract_all group"));
            }
            let (flags, body) = regex.split_at(regex.find(')').map_or(0, |i| i + 1));
            format!(
                "extractAllGroupsHorizontal({s}, {})[{}]",
                quoted_text(&format!("{flags}({body})")),
                group + 1
            )
        }
        _ => return Ok(None),
    };
    Ok(Some((sql, texts)))
}
