//! `compare_allocations`: each analysed construct's peak allocation against its recorded peak.

use std::collections::BTreeMap;

use crate::depth::models::AllocationBudget;

/// Every peak further than the margin from its record, either way, and every peak without one.
pub fn compare_allocations(
    budget: &AllocationBudget,
    measured: &BTreeMap<String, u64>,
) -> Vec<String> {
    let mut problems: Vec<String> = budget
        .peaks
        .keys()
        .filter(|name| !measured.contains_key(*name))
        .map(|name| format!("{name}: recorded, but not measured"))
        .collect();
    let margin: u64 = budget.margin_bytes;
    for (name, &bytes) in measured {
        let Some(&recorded) = budget.peaks.get(name) else {
            problems.push(format!(
                "{name}: allocated {bytes} bytes, but has no recorded peak; record it with `make allocation-budget`"
            ));
            continue;
        };
        if bytes > recorded.saturating_add(margin) {
            problems.push(format!(
                "{name}: allocated {bytes} bytes, {} over the recorded {recorded} (margin {margin}); a change made this analysis allocate more",
                bytes - recorded
            ));
        } else if bytes < recorded.saturating_sub(margin) {
            problems.push(format!(
                "{name}: allocated {bytes} bytes, {} under the recorded {recorded} (margin {margin}); record the saving with `make allocation-budget`",
                recorded - bytes
            ));
        }
    }
    problems
}
