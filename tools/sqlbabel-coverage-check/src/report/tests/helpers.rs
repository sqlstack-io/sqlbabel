use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::check::main::check_coverage::check_coverage;
use crate::check::models::{FormState, LocalVerdict};
use crate::check::tests::helpers::{
    TREE, case_line, form, replace, review, rewrite_select_17, select_17, with_fields,
};
use crate::formats::main::load_coverage::load_coverage;
use crate::report::main::snapshot::snapshot;

use crate::formats::constants::SNAPSHOT_FORMAT;
use crate::report::models::{ReceiptDisagreements, Snapshot};

pub(crate) fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

/// One verified, one excluded and one unverified form, with one satisfied obligation.
pub(crate) fn base() -> Snapshot {
    Snapshot {
        format: SNAPSHOT_FORMAT.to_owned(),
        catalogue_commit: "e863d7de60ef88df1bce25a018f6592647b5729c".to_owned(),
        catalogue_files: BTreeMap::from([("catalogue/query.toml".to_owned(), "a".repeat(64))]),
        parser_tree: Some("0123456789abcdef0123456789abcdef01234567".to_owned()),
        forms: BTreeMap::from([
            ("sf.query.select".to_owned(), FormState::Verified),
            ("sf.query.select.top".to_owned(), FormState::Excluded),
            ("sf.query.with".to_owned(), FormState::Unverified),
        ]),
        satisfied_obligations: BTreeSet::from(["sf.query.select.o001".to_owned()]),
        parsed_cases: BTreeSet::from(["sf.query.select.k1".to_owned()]),
        refused_cases: BTreeSet::from(["sf.query.with.k2".to_owned()]),
        syntax_error_cases_rejected: BTreeSet::from(["sf.query.select.k3".to_owned()]),
        syntax_error_cases_accepted: BTreeSet::new(),
        documented_cases: BTreeSet::new(),
        receipt_contradictions: Some(BTreeSet::new()),
        unjudged_receipts: Some(BTreeSet::new()),
        orphaned_refusals: Some(BTreeSet::new()),
        adopted_former_orphans: Some(BTreeSet::new()),
        adopted_rows: Some(BTreeSet::new()),
        required_obligations: None,
    }
}

/// What `base()` contradicts today: its one Snowflake-parsed case the parser refuses.
pub(crate) fn listed_today() -> ReceiptDisagreements {
    ReceiptDisagreements {
        parsed_cases_refused: BTreeMap::from([(
            "sf.query.with".to_owned(),
            BTreeSet::from(["k2".to_owned()]),
        )]),
        ..ReceiptDisagreements::default()
    }
}

/// `base()` with `sf.query.select.k4`, a documented case, accepted against its syntax error.
pub(crate) fn documented_false_accept(mut snapshot: Snapshot) -> Snapshot {
    snapshot
        .syntax_error_cases_accepted
        .insert("sf.query.select.k4".to_owned());
    snapshot
        .documented_cases
        .insert("sf.query.select.k4".to_owned());
    snapshot
}

/// `listed_today()` with `sf.query.select.k4` listed as an accepted syntax error.
pub(crate) fn listing_k4() -> ReceiptDisagreements {
    ReceiptDisagreements {
        syntax_errors_accepted: BTreeMap::from([(
            "sf.query.select".to_owned(),
            BTreeSet::from(["k4".to_owned()]),
        )]),
        ..listed_today()
    }
}

/// `listed_today()` with `retired-1`, a receipt no obligation judges, listed.
pub(crate) fn listing_retired() -> ReceiptDisagreements {
    ReceiptDisagreements {
        other_receipts_contradicted: BTreeSet::from(["retired-1".to_owned()]),
        ..listed_today()
    }
}

/// `snapshot` with `sf.query.select.k5`'s syntax-error receipt left without its case.
pub(crate) fn reject_case_removed(snapshot: Snapshot) -> Snapshot {
    Snapshot {
        orphaned_refusals: Some(BTreeSet::from(["sf.query.select.k5".to_owned()])),
        ..snapshot
    }
}

/// `listed_today()` giving `sf.query.select.k5`'s removal `reason`.
pub(crate) fn removal_listed(reason: &str) -> ReceiptDisagreements {
    ReceiptDisagreements {
        removed_cases: BTreeMap::from([("sf.query.select.k5".to_owned(), reason.to_owned())]),
        ..listed_today()
    }
}

/// Makes `select-17` an observe case whose receipt records `phase` and `errno`.
pub(crate) fn observed_select_17(root: &Path, phase: &str, errno: i64) {
    rewrite_select_17(
        root,
        &with_fields(&select_17(), serde_json::json!({"expect": "observe"})),
    );
    replace(
        root,
        "receipts/run-1.jsonl",
        "\"phase\":\"accepted\"",
        &format!("\"errno\":{errno},\"phase\":\"{phase}\""),
    );
}

/// Makes `select-from` an observe case whose receipt is a syntax error with `errno`.
pub(crate) fn observed_select_from(root: &Path, errno: i64) {
    let case: String = case_line("select-from", "sf.query.select.o002", "SELECT FROM", &[]);
    replace(
        root,
        "cases/query.jsonl",
        &case,
        &with_fields(&case, serde_json::json!({"expect": "observe"})),
    );
    replace(
        root,
        "receipts/run-1.jsonl",
        "\"phase\":\"syntax_error\"",
        &format!("\"errno\":{errno},\"phase\":\"syntax_error\""),
    );
}

/// Marks `select-from` with `mark` in `marks/query.jsonl`.
pub(crate) fn mark_select_from(root: &Path, mark: &str) {
    let coverage = load_coverage(root, None).expect("load");
    let case = coverage.cases["query"]
        .iter()
        .find(|case| case.case_id == "select-from")
        .expect("select-from");
    let line: String = serde_json::json!({
        "case_id": case.case_id,
        "sql_sha256": case.sql_sha256,
        "obligations": case.obligations,
        "mark": mark,
    })
    .to_string();
    std::fs::create_dir_all(root.join("marks")).expect("marks directory");
    std::fs::write(root.join("marks/query.jsonl"), format!("{line}\n")).expect("write marks");
}

/// The snapshot of the tree at `root` under `parse`.
pub(crate) fn snapshot_with(root: &Path, parse: fn(&str) -> LocalVerdict) -> Snapshot {
    let coverage = load_coverage(root, None).expect("load");
    snapshot(
        &check_coverage(&coverage, Some(TREE), &parse),
        &coverage,
        "catalogue",
    )
}

/// Retires `sf.query.select.top`, which verifies in the verified tree, and re-pins the reviews.
pub(crate) fn retire_select_top(root: &Path) {
    let top: String = form("sf.query.select.top", "SELECT TOP <n> <expr>");
    let retired: String = top.replace("status = \"catalogued\"", "status = \"absent_from_source\"");
    replace(root, "catalogue/query.toml", &top, &retired);
    review(root);
}

/// `sf.query.select.k3`, a case `base()` judges, gone and its receipt adopted with any reason.
pub(crate) fn adopting_k3(mut snapshot: Snapshot) -> Snapshot {
    snapshot
        .syntax_error_cases_rejected
        .remove("sf.query.select.k3");
    snapshot.adopted_rows = Some(BTreeSet::from(["sf.query.select.k3".to_owned()]));
    snapshot
}

/// `listed_today()` giving `sf.query.select.k3`'s removal a reason.
pub(crate) fn k3_removal_listed() -> ReceiptDisagreements {
    ReceiptDisagreements {
        removed_cases: BTreeMap::from([(
            "sf.query.select.k3".to_owned(),
            "the documentation no longer shows it".to_owned(),
        )]),
        ..listed_today()
    }
}

/// `snapshot` with `sf.query.select.k5`'s refusal adopted as a former orphan.
pub(crate) fn adopting_k5(snapshot: Snapshot) -> Snapshot {
    Snapshot {
        adopted_former_orphans: Some(BTreeSet::from(["sf.query.select.k5".to_owned()])),
        ..snapshot
    }
}

/// `base()` with `sf.query.select` unverified and its obligation still required and unsatisfied.
pub(crate) fn select_lost(head: Snapshot) -> Snapshot {
    let mut head: Snapshot = Snapshot {
        required_obligations: Some(BTreeSet::from(["sf.query.select.o001".to_owned()])),
        ..head
    };
    head.forms
        .insert("sf.query.select".to_owned(), FormState::Unverified);
    head.satisfied_obligations.clear();
    head
}
