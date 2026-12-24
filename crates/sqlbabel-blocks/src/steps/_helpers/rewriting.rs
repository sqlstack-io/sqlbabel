//! Replacing the sites a writer lowers with calls of their steps.

use std::cmp::Reverse;
use std::ops::Range;

use crate::steps::constants::STEP_CALL;
use crate::steps::models::StepSite;

/// One span of a site the writer lowers: its step id, the span, and the first span of each operand inside it.
pub(crate) struct Occurrence {
    step: String,
    span: Range<usize>,
    operands: Vec<Range<usize>>,
}

/// Each span of each site whose step `lowers` accepts and that holds every operand, outermost first.
pub(crate) fn occurrences(sites: &[StepSite], lowers: impl Fn(&str) -> bool) -> Vec<Occurrence> {
    let mut found: Vec<Occurrence> = Vec::new();
    for site in sites.iter().filter(|site| lowers(&site.step)) {
        for span in &site.spans {
            let operands: Option<Vec<Range<usize>>> = site
                .operands
                .iter()
                .map(|operand| inside(&operand.spans, span))
                .collect();
            if let Some(operands) = operands {
                found.push(Occurrence {
                    step: site.step.clone(),
                    span: span.clone(),
                    operands,
                });
            }
        }
    }
    found.sort_by_key(|occurrence| (occurrence.span.start, Reverse(occurrence.span.end)));
    found
}

/// The first of `spans` inside `outer`.
fn inside(spans: &[Range<usize>], outer: &Range<usize>) -> Option<Range<usize>> {
    spans
        .iter()
        .find(|span| span.start >= outer.start && span.end <= outer.end)
        .cloned()
}

/// `sql[range]` with each outermost occurrence inside it replaced by a call of its step over its operands, rewritten the same way.
pub(crate) fn rendered(sql: &str, range: Range<usize>, found: &[Occurrence]) -> String {
    let mut text = String::with_capacity(range.len());
    let mut at = range.start;
    for occurrence in found {
        let span = &occurrence.span;
        if span.start < at || span.end > range.end {
            continue;
        }
        text.push_str(&sql[at..span.start]);
        let mut arguments: Vec<String> = vec![format!("'{}'", occurrence.step)];
        for operand in &occurrence.operands {
            arguments.push(rendered(sql, operand.clone(), found));
        }
        text.push_str(&format!("{STEP_CALL}({})", arguments.join(", ")));
        at = span.end;
    }
    text.push_str(&sql[at..range.end]);
    text
}
