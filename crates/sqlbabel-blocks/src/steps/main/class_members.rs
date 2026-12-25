//! `class_members`: the type tuples a step's proof must cover for one type class.

use std::collections::BTreeSet;

use crate::steps::models::{TypeTuple, WidthThresholds};

/// The members of a class with `tuples`, each the `(precision, scale)` of every operand and then of the result, that a proof of the class must run, given the widths at which a writer changes its storage. They are, for every position: the tuples holding the least and greatest precision and scale; for every threshold the class spans, the tuple nearest it on each side; and for every pair of parameters equal in some tuple, one tuple where they are equal and one where they differ. Each choice is the least such tuple, so the members depend on the set alone; sorted, without repeats.
pub fn class_members(tuples: &BTreeSet<TypeTuple>, widths: &WidthThresholds) -> Vec<TypeTuple> {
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
    tuples
        .iter()
        .filter_map(|tuple| rank(tuple).map(|score| (score, tuple)))
        .min()
        .map(|(_, tuple)| tuple.clone())
}
