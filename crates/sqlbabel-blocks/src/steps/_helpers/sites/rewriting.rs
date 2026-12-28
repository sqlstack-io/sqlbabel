//! Replacing the sites a writer lowers with calls of their steps.

use std::cmp::Reverse;
use std::ops::Range;

use sqlbabel_diagnostics::failures::constants::{
    RAISE_ID_DIGITS, RAISE_ID_MARKER, UNIDENTIFIED_RAISE,
};

use crate::blocks::constants::RAISE_MARKER;
use crate::macros::constants::{HELPER_CALL_PREFIX, SITE_PARAMETER};
use crate::macros::main::all_helper_macros::all_helper_macros;
use crate::raises::constants::RAISE_OPENING;
use crate::steps::_helpers::catalogue::numbers::{DIVIDE, restored_divisor};
use crate::steps::constants::{DECIMAL38_FAMILY, STEP_CALL};
use crate::steps::main::all_steps::all_steps;
use crate::steps::models::{Discharge, OperandType, SortOrder, StepSite};

/// One span of a site the writer lowers: its step id, the span, the first span of each operand inside it with the DECIMAL type a NUMBER operand is cast to, and each of the step's guard messages as the span's own raise writes it, still quoted for SQL.
pub(crate) struct Occurrence {
    step: String,
    span: Range<usize>,
    operands: Vec<(Range<usize>, Option<String>)>,
    guards: Vec<String>,
}

/// Outermost first, spans holding their operands and guards that `lowers` accepts as calls; ORDER BY modifiers stay on the parsed key.
pub(crate) fn occurrences(
    sql: &str,
    sites: &[StepSite],
    lowers: impl Fn(&StepSite) -> bool,
) -> Vec<Occurrence> {
    let mut found: Vec<Occurrence> = Vec::new();
    for site in sites.iter().filter(|site| lowers(site)) {
        if SortOrder::named(&site.step).is_some() {
            continue;
        }
        let guards = all_steps()
            .iter()
            .find(|step| step.id == site.step)
            .map_or(&[][..], |step| step.guards);
        for span in &site.spans {
            let operands: Option<Vec<(Range<usize>, Option<String>)>> = site
                .operands
                .iter()
                .map(|operand| Some((inside(&operand.spans, span)?, decimal(&operand.family))))
                .collect();
            let Some(operands) = operands else {
                continue;
            };
            let ranges: Vec<Range<usize>> =
                operands.iter().map(|(range, _)| range.clone()).collect();
            let mut raised: Vec<String> = own_raises(sql, span, &ranges);
            raised.extend(helper_raises(sql, span, &ranges));
            let messages: Option<Vec<String>> = guards
                .iter()
                .map(|guard| {
                    raised_message(&raised, guard.raises).or_else(|| {
                        let Discharge::Literal { operand, holds, .. } = guard.discharge else {
                            return None;
                        };
                        holds(sql.get(ranges.get(operand)?.clone())?)
                            .then(|| guard.raises.replace('\'', "''"))
                    })
                })
                .collect();
            if let Some(guards) = messages {
                found.push(Occurrence {
                    step: site.step.clone(),
                    span: span.clone(),
                    operands,
                    guards,
                });
            }
        }
    }
    found.sort_by_key(|occurrence| {
        let wraps = occurrence
            .operands
            .iter()
            .any(|(span, _)| span == &occurrence.span);
        (occurrence.span.start, Reverse(occurrence.span.end), !wraps)
    });
    found
}

/// Each operand type of step `id`, in its order; none for an unregistered step.
fn operand_types(id: &str) -> Vec<OperandType> {
    let mut types: Vec<OperandType> = Vec::new();
    if let Some(step) = all_steps().iter().find(|step| step.id == id) {
        for operand in step.operands {
            types.push(operand.ty);
        }
    }
    types
}

/// The literal of `raised` that is the reader's raise of `guard`'s message, if any.
fn raised_message(raised: &[String], guard: &str) -> Option<String> {
    let quoted = guard.replace('\'', "''");
    raised
        .iter()
        .find(|message| unidentified(message) == quoted)
        .cloned()
}

/// The messages, still quoted for SQL, of the raises `sql[span]` writes outside every operand: the step's block wrote them, so no query text can stand in for one.
fn own_raises(sql: &str, span: &Range<usize>, operands: &[Range<usize>]) -> Vec<String> {
    let text = &sql[span.clone()];
    let mut messages: Vec<String> = Vec::new();
    for (index, _) in text.match_indices(RAISE_OPENING) {
        let start = span.start + index + RAISE_OPENING.len();
        let Some(length) = sql[start..span.end].find(RAISE_MARKER) else {
            continue;
        };
        let end = start + length;
        if operands
            .iter()
            .all(|operand| end <= operand.start || start >= operand.end)
        {
            messages.push(sql[start..end].to_owned());
        }
    }
    messages
}

/// The messages, still quoted for SQL, that each helper macro `sql[span]` calls outside every operand raises at the site its call names: the helper's registered body writes each around that site, so no query text can stand in for one. A raise whose text ends in a computed tail is left out.
fn helper_raises(sql: &str, span: &Range<usize>, operands: &[Range<usize>]) -> Vec<String> {
    let text = &sql[span.clone()];
    let site_between = format!("' || {SITE_PARAMETER} || '");
    let mut messages: Vec<String> = Vec::new();
    for helper in all_helper_macros() {
        let call = format!("{HELPER_CALL_PREFIX}{}('", helper.name);
        for (index, _) in text.match_indices(&call) {
            let start = span.start + index;
            if operands
                .iter()
                .any(|operand| start >= operand.start && start < operand.end)
            {
                continue;
            }
            let site_start = start + call.len();
            let Some(length) = sql[site_start..span.end].find('\'') else {
                continue;
            };
            let site = &sql[site_start..site_start + length];
            let body = (helper.body)();
            for (index, _) in body.match_indices(RAISE_OPENING) {
                let raised = &body[index + RAISE_OPENING.len()..];
                let Some(end) = raised.find(RAISE_MARKER) else {
                    continue;
                };
                let Some((tag, text)) = raised[..end].split_once(&site_between) else {
                    continue;
                };
                if !text.contains("' || ") {
                    messages.push(format!("{tag}{site}{text}"));
                }
            }
        }
    }
    messages
}

/// `message` with the raise ID after its tag written as an unidentified raise's, `tag#?: text`.
fn unidentified(message: &str) -> String {
    let Some(at) = message.find(RAISE_ID_MARKER) else {
        return message.to_owned();
    };
    let id = &message[at + RAISE_ID_MARKER.len_utf8()..];
    match id.get(..RAISE_ID_DIGITS) {
        Some(digits) if digits.bytes().all(|byte| byte.is_ascii_hexdigit()) => format!(
            "{}{RAISE_ID_MARKER}{UNIDENTIFIED_RAISE}{}",
            &message[..at],
            &id[RAISE_ID_DIGITS..]
        ),
        _ => message.to_owned(),
    }
}

/// Cast each numeric operand to the precise type the step proof covers.
fn decimal(family: &str) -> Option<String> {
    if family == DECIMAL38_FAMILY {
        return Some("DECIMAL(38,0)".to_owned());
    }
    let numbers = family.strip_prefix("number(")?.strip_suffix(')')?;
    Some(format!("DECIMAL({numbers})"))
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
    for (index, occurrence) in found.iter().enumerate() {
        let span = &occurrence.span;
        if span.start < at || span.end > range.end {
            continue;
        }
        text.push_str(&sql[at..span.start]);
        let mut arguments: Vec<String> = vec![format!("'{}'", occurrence.step)];
        let mut window = String::new();
        let types = operand_types(&occurrence.step);
        for (k, (operand, cast)) in occurrence.operands.iter().enumerate() {
            let value = rendered(sql, operand.clone(), &found[index + 1..]);
            if types.get(k) == Some(&OperandType::Window) {
                window = value;
                continue;
            }
            arguments.push(match cast {
                Some(ty) if occurrence.step == DIVIDE.id && k == 1 => {
                    let right = restored_divisor(&value, ty).unwrap_or(value);
                    format!("CAST({right} AS {ty})")
                }
                Some(ty) => format!("CAST({value} AS {ty})"),
                None => value,
            });
        }
        arguments.extend(
            occurrence
                .guards
                .iter()
                .map(|message| format!("'{message}'")),
        );
        text.push_str(&format!("{STEP_CALL}({}){window}", arguments.join(", ")));
        at = span.end;
    }
    text.push_str(&sql[at..range.end]);
    text
}
