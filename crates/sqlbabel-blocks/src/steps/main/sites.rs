//! `sites`: converted SQL without its step markers, and the sites they marked in it.

use std::collections::BTreeMap;

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::steps::_helpers::sites::markers::{next_marker, place};
use crate::steps::_helpers::sites::marking::opening;
use crate::steps::models::StepSite;

/// `sql` without its step markers, and each site `log` registered that the markers place in it, in registration order. Only text opening with the log's nonce is a marker, so delimiters in a query's own text stay text. Refuses a marker that is malformed, unclosed, crossed by another or names a site or operand never registered.
pub fn sites(sql: &str, log: &ProvenanceLog) -> Result<(String, Vec<StepSite>), String> {
    let registered: Vec<(String, Vec<String>)> = log.step_sites();
    if registered.is_empty() {
        return Ok((sql.to_owned(), Vec::new()));
    }
    let opening = opening(log);
    let mut stripped = String::with_capacity(sql.len());
    let mut open: Vec<((usize, Option<usize>), usize)> = Vec::new();
    let mut found: BTreeMap<usize, StepSite> = BTreeMap::new();
    let mut rest = sql;
    while let Some((before, (closing, site, operand), after)) = next_marker(rest, &opening)? {
        stripped.push_str(before);
        rest = after;
        let known = registered
            .get(site)
            .is_some_and(|(_, families)| operand.is_none_or(|k| k < families.len()));
        if !known {
            return Err(format!(
                "step marker names unregistered site {site} or its operand"
            ));
        }
        if !closing {
            open.push(((site, operand), stripped.len()));
            continue;
        }
        match open.pop() {
            Some((named, at)) if named == (site, operand) => {
                found = place(found, &registered, named, at..stripped.len());
            }
            _ => return Err(format!("step marker closes site {site} out of order")),
        }
    }
    stripped.push_str(rest);
    if !open.is_empty() {
        return Err("unbalanced step markers".to_owned());
    }
    let placed: Vec<StepSite> = found
        .into_values()
        .filter(|site| !site.spans.is_empty())
        .collect();
    Ok((stripped, placed))
}
