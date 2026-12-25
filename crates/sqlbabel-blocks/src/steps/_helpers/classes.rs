//! Type classes of a typed step: the text two lowerings share, a class's members and its key.

use crate::steps::models::{Step, WidthThresholds};
use crate::steps::types::TypeTuple;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use std::collections::BTreeSet;

/// The key of the class of operand `types` of NUMBER step `step` for a writer that lowers them to `writer` and whose storage changes at `widths`: the step id, the structure ([`class_text`]) of the step's DuckDB lowering and of `writer`, and the widths, so a change to any gives a new class. `None` when the step's DuckDB lowering refuses `types`.
pub(crate) fn class_key(
    step: &Step,
    types: &[SnowflakeType],
    writer: &str,
    widths: &WidthThresholds,
) -> Option<String> {
    let names: Vec<String> = step
        .operands
        .iter()
        .map(|operand| format!("{{{}}}", operand.name))
        .collect();
    let Ok(duckdb) = (step.lowering)(&names, types, &ProvenanceLog::default()) else {
        return None;
    };
    Some(format!(
        "step {}\nduckdb {}\nwriter {}\nprecision widths {:?}\nscale widths {:?}",
        step.id,
        class_text(&duckdb),
        class_text(writer),
        widths.precision,
        widths.scale
    ))
}

/// The members of a class with `tuples`, each the `(precision, scale)` of every operand and then of the result, that a proof of the class must run, given the widths at which a writer changes its storage. They are, for every position: the tuples holding the least and greatest precision and scale; for every threshold the class spans, the tuple nearest it on each side; and for every pair of parameters equal in some tuple, one tuple where they are equal and one where they differ. Each choice is the least such tuple, so the members depend on the set alone; sorted, without repeats.
pub(crate) fn class_members(
    tuples: &BTreeSet<TypeTuple>,
    widths: &WidthThresholds,
) -> Vec<TypeTuple> {
    let mut members: BTreeSet<TypeTuple> = BTreeSet::new();
    let Some(first) = tuples.first() else {
        return Vec::new();
    };
    let parameters: Vec<(usize, bool)> = (0..first.len())
        .flat_map(|position| [(position, false), (position, true)])
        .collect();
    let value = |tuple: &TypeTuple, (position, scale): (usize, bool)| {
        let (precision, s) = tuple[position];
        if scale { s } else { precision }
    };
    for &parameter in &parameters {
        members.extend(least(tuples, |t| Some(value(t, parameter))));
        members.extend(least(tuples, |t| Some(u8::MAX - value(t, parameter))));
        let cuts = if parameter.1 {
            widths.scale
        } else {
            widths.precision
        };
        for &cut in cuts {
            let below = least(tuples, |t| {
                (value(t, parameter) <= cut).then(|| cut - value(t, parameter))
            });
            let above = least(tuples, |t| {
                (value(t, parameter) > cut).then(|| value(t, parameter) - cut)
            });
            if let (Some(below), Some(above)) = (below, above) {
                members.extend([below, above]);
            }
        }
    }
    for (k, &left) in parameters.iter().enumerate() {
        for &right in &parameters[k + 1..] {
            let equal = least(tuples, |t| (value(t, left) == value(t, right)).then_some(0));
            if equal.is_some() {
                members.extend(equal);
                members.extend(least(tuples, |t| {
                    (value(t, left) != value(t, right)).then_some(0)
                }));
            }
        }
    }
    members.into_iter().collect()
}

/// The least tuple by `rank`, then by the tuple itself, among those `rank` scores.
fn least(
    tuples: &BTreeSet<TypeTuple>,
    rank: impl Fn(&TypeTuple) -> Option<u8>,
) -> Option<TypeTuple> {
    let mut best: Option<(u8, &TypeTuple)> = None;
    for tuple in tuples {
        if let Some(score) = rank(tuple)
            && best.is_none_or(|least| (score, tuple) < least)
        {
            best = Some((score, tuple));
        }
    }
    best.map(|(_, tuple)| tuple.clone())
}

/// `sql` with each numeric literal outside quotes replaced by `#`, so lowerings that differ only in type-derived numbers share one structure. Digits inside an identifier or a quoted string stay as they are.
pub(crate) fn class_text(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut quote: Option<char> = None;
    let mut word = false;
    let mut chars = sql.char_indices().peekable();
    while let Some((_, c)) = chars.next() {
        if let Some(open) = quote {
            quote = (c != open).then_some(open);
            out.push(c);
            continue;
        }
        if c == '\'' || c == '"' {
            quote = Some(c);
            word = false;
            out.push(c);
            continue;
        }
        if !c.is_ascii_digit() || word {
            word = c.is_ascii_alphanumeric() || c == '_';
            out.push(c);
            continue;
        }
        let mut dotted = false;
        while let Some(&(at, next)) = chars.peek() {
            let fraction =
                next == '.' && !dotted && sql[at + 1..].starts_with(|d: char| d.is_ascii_digit());
            if !next.is_ascii_digit() && !fraction {
                break;
            }
            dotted |= next == '.';
            chars.next();
        }
        out.push('#');
    }
    out
}
