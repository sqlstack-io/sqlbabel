//! `release_lines`: the receipts the engine pin and floor set aside, and the cases whose phase changed between admitted releases, by release.

use std::collections::BTreeMap;

use crate::check::models::CheckResult;
use crate::formats::constants::RELEASE_NAMED_CASES;
use crate::report::types::ReleasesOf;

/// One line per release that set receipts aside or changed a phase, with its case count and the first cases by id.
pub fn release_lines(check: &CheckResult) -> Vec<String> {
    let kinds: [(&str, ReleasesOf); 3] = [
        (
            "receipts newer than engine_pin, counted once the pin moves to",
            |note| note.above_pin.iter().collect(),
        ),
        (
            "receipts older than engine_floor, no longer counted, from",
            |note| note.below_floor.iter().collect(),
        ),
        ("phase changed, the newest release deciding, in", |note| {
            note.changed_in.iter().collect()
        }),
    ];
    let mut lines: Vec<String> = Vec::new();
    for (heading, releases_of) in kinds {
        let mut by_release: BTreeMap<&String, Vec<&str>> = BTreeMap::new();
        for (case, note) in &check.releases {
            for release in releases_of(note) {
                by_release.entry(release).or_default().push(case);
            }
        }
        lines.extend(
            by_release
                .into_iter()
                .map(|(release, cases)| release_line(heading, release, &cases)),
        );
    }
    lines
}

/// `heading release: N cases: a, b, ...`, naming at most `RELEASE_NAMED_CASES`.
fn release_line(heading: &str, release: &str, cases: &[&str]) -> String {
    let named: Vec<&str> = cases.iter().take(RELEASE_NAMED_CASES).copied().collect();
    let rest: usize = cases.len().saturating_sub(named.len());
    let more: String = match rest {
        0 => String::new(),
        _ => format!(" and {rest} more"),
    };
    format!(
        "  {heading} {release}: {} cases: {}{more}",
        cases.len(),
        named.join(", ")
    )
}
