//! Finding and reading step markers.

use std::collections::BTreeMap;
use std::ops::Range;

use crate::steps::constants::{CLOSING, MARKER_CLOSE, OPERAND_TAG, SITE_TAG};
use crate::steps::models::{SiteOperand, StepSite};

/// A marker: whether it closes, the site it names and the operand position, if an operand's.
pub(crate) type Marker = (bool, usize, Option<usize>);

/// `rest` split at its first marker, one starting with `opening`: the text before it, the marker and the text after; `None` without one. Delimiters without the opening are text.
pub(crate) fn next_marker<'a>(
    rest: &'a str,
    opening: &str,
) -> Result<Option<(&'a str, Marker, &'a str)>, String> {
    let Some(start) = rest.find(opening) else {
        return Ok(None);
    };
    let after = &rest[start + opening.len()..];
    let end = after
        .find(MARKER_CLOSE)
        .ok_or_else(|| "unclosed step marker".to_owned())?;
    Ok(Some((
        &rest[..start],
        marker(&after[..end])?,
        &after[end + MARKER_CLOSE.len_utf8()..],
    )))
}

/// `found` with `span` recorded as an occurrence of the site or operand `named` names, among the sites `registered` lists.
pub(crate) fn place(
    mut found: BTreeMap<usize, StepSite>,
    registered: &[(String, Vec<String>)],
    (site, operand): (usize, Option<usize>),
    span: Range<usize>,
) -> BTreeMap<usize, StepSite> {
    let Some((step, families)) = registered.get(site) else {
        return found;
    };
    let entry = found
        .entry(site)
        .or_insert_with(|| unplaced(step, families));
    match operand {
        Some(k) => entry.operands[k].spans.push(span),
        None => entry.spans.push(span),
    }
    found
}

/// A site of `step` found nowhere yet, with an empty operand for each family.
fn unplaced(step: &str, families: &[String]) -> StepSite {
    StepSite {
        step: step.to_owned(),
        spans: Vec::new(),
        operands: families
            .iter()
            .map(|family| SiteOperand {
                family: family.clone(),
                spans: Vec::new(),
            })
            .collect(),
    }
}

/// What `token`, the text between a marker's delimiters, names: `s3`, `/s3`, `o3.1` or `/o3.1`.
fn marker(token: &str) -> Result<Marker, String> {
    let (closing, tagged) = match token.strip_prefix(CLOSING) {
        Some(tagged) => (true, tagged),
        None => (false, token),
    };
    let malformed = || format!("malformed step marker `{token}`");
    if let Some(site) = tagged.strip_prefix(SITE_TAG) {
        let site = site.parse::<usize>().map_err(|_| malformed())?;
        return Ok((closing, site, None));
    }
    let (site, operand) = tagged
        .strip_prefix(OPERAND_TAG)
        .and_then(|numbers| numbers.split_once('.'))
        .ok_or_else(malformed)?;
    Ok((
        closing,
        site.parse::<usize>().map_err(|_| malformed())?,
        Some(operand.parse::<usize>().map_err(|_| malformed())?),
    ))
}
