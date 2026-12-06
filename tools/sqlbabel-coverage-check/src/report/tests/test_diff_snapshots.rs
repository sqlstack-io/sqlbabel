use std::collections::{BTreeMap, BTreeSet};

use crate::check::models::FormState;
use crate::report::main::diff_fails::diff_fails;
use crate::report::main::diff_snapshots::diff_snapshots;
use crate::report::models::{ReceiptDisagreements, Snapshot, SnapshotDiff};
use crate::report::tests::helpers::{
    adopting_k3, adopting_k5, base, documented_false_accept, ids, k3_removal_listed, listed_today,
    listing_k4, listing_retired, reject_case_removed, removal_listed, select_lost,
};
use crate::report::tests::test_types::{
    BaseDiffTestCase, BaselineFieldTestCase, DiffTestCase, DisagreementTestCase,
    FormerOrphanTestCase, RemovedCaseTestCase, TargetLossTestCase,
};

#[test]
fn given_a_later_snapshot_when_diffing_then_regressions_and_catalogue_changes_are_named() {
    let test_cases = [
        DiffTestCase {
            description: "only the parser tree moved",
            fails: false,
            head: |head| Snapshot {
                parser_tree: None,
                ..head
            },
            expected_diff: SnapshotDiff::default(),
        },
        DiffTestCase {
            description: "a verified form went stale and an excluded one lost its review",
            fails: true,
            head: |mut head| {
                head.forms
                    .insert("sf.query.select".to_owned(), FormState::Unverified);
                head.forms
                    .insert("sf.query.select.top".to_owned(), FormState::Unverified);
                head.satisfied_obligations.clear();
                head
            },
            expected_diff: SnapshotDiff {
                forms_lost: ids(&["sf.query.select", "sf.query.select.top"]),
                obligations_lost: ids(&["sf.query.select.o001"]),
                ..SnapshotDiff::default()
            },
        },
        DiffTestCase {
            description: "a form verified that was not: a gain, failing until the baseline claims it",
            fails: true,
            head: |mut head| {
                head.forms
                    .insert("sf.query.with".to_owned(), FormState::Verified);
                head.satisfied_obligations
                    .insert("sf.query.with.o001".to_owned());
                head
            },
            expected_diff: SnapshotDiff {
                forms_gained: ids(&["sf.query.with"]),
                obligations_gained: ids(&["sf.query.with.o001"]),
                ..SnapshotDiff::default()
            },
        },
        DiffTestCase {
            description: "a form newly excluded by review, with no obligation gained, fails too",
            fails: true,
            head: |mut head| {
                head.forms
                    .insert("sf.query.with".to_owned(), FormState::Excluded);
                head
            },
            expected_diff: SnapshotDiff {
                forms_gained: ids(&["sf.query.with"]),
                ..SnapshotDiff::default()
            },
        },
        DiffTestCase {
            description: "obligations gained past 999 are listed by number, not as text, and fail",
            fails: true,
            head: |mut head| {
                for number in ["o1000", "o999", "o100"] {
                    head.satisfied_obligations
                        .insert(format!("sf.query.with.{number}"));
                }
                head
            },
            expected_diff: SnapshotDiff {
                obligations_gained: ids(&[
                    "sf.query.with.o100",
                    "sf.query.with.o999",
                    "sf.query.with.o1000",
                ]),
                ..SnapshotDiff::default()
            },
        },
        DiffTestCase {
            description: "the catalogue changed: a file hash, a form added and one removed",
            fails: true,
            head: |mut head| {
                head.catalogue_files
                    .insert("catalogue/query.toml".to_owned(), "b".repeat(64));
                head.catalogue_files
                    .insert("aliases.toml".to_owned(), "c".repeat(64));
                head.forms.remove("sf.query.with");
                head.forms
                    .insert("sf.query.values".to_owned(), FormState::Unverified);
                head
            },
            expected_diff: SnapshotDiff {
                catalogue_files_changed: ids(&["aliases.toml", "catalogue/query.toml"]),
                forms_added: ids(&["sf.query.values"]),
                forms_removed: ids(&["sf.query.with"]),
                ..SnapshotDiff::default()
            },
        },
        DiffTestCase {
            description: "a case Snowflake parsed and the base parser accepted is now rejected",
            fails: true,
            head: |mut head| {
                head.parsed_cases.remove("sf.query.select.k1");
                head.refused_cases.insert("sf.query.select.k1".to_owned());
                head
            },
            expected_diff: SnapshotDiff {
                parsed_cases_refused: ids(&["sf.query.select.k1"]),
                unlisted_parsed_cases_refused: ids(&["sf.query.select.k1"]),
                ..SnapshotDiff::default()
            },
        },
        DiffTestCase {
            description: "a refused case now parsing, or one leaving the receipts, is no regression but resolves its entry",
            fails: true,
            head: |mut head| {
                head.refused_cases.remove("sf.query.with.k2");
                head.parsed_cases.insert("sf.query.with.k2".to_owned());
                head.parsed_cases.remove("sf.query.select.k1");
                head
            },
            expected_diff: SnapshotDiff {
                disagreements_resolved: ids(&["sf.query.with.k2"]),
                ..SnapshotDiff::default()
            },
        },
        DiffTestCase {
            description: "a receipt the head newly contradicts, cited by a form or not, is a regression",
            fails: true,
            head: |head| Snapshot {
                receipt_contradictions: Some(BTreeSet::from(["retired-1".to_owned()])),
                ..head
            },
            expected_diff: SnapshotDiff {
                receipts_contradicted: ids(&["retired-1"]),
                unlisted_receipts_contradicted: ids(&["retired-1"]),
                ..SnapshotDiff::default()
            },
        },
        DiffTestCase {
            description: "a documented case's receipt newly contradicted is listed apart",
            fails: true,
            head: |mut head| {
                head.documented_cases
                    .insert("sf.query.select.k3".to_owned());
                head.receipt_contradictions =
                    Some(BTreeSet::from(["sf.query.select.k3".to_owned()]));
                head
            },
            expected_diff: SnapshotDiff {
                documented_receipts_contradicted: ids(&["sf.query.select.k3"]),
                unlisted_receipts_contradicted: ids(&["sf.query.select.k3"]),
                ..SnapshotDiff::default()
            },
        },
        DiffTestCase {
            description: "a receipt without SQL to judge is listed, not a regression",
            fails: false,
            head: |head| Snapshot {
                unjudged_receipts: Some(BTreeSet::from(["retired-2".to_owned()])),
                ..head
            },
            expected_diff: SnapshotDiff {
                unjudged_receipts: ids(&["retired-2"]),
                ..SnapshotDiff::default()
            },
        },
        DiffTestCase {
            description: "a verified form removed from the catalogue is also lost",
            fails: true,
            head: |mut head| {
                head.forms.remove("sf.query.select");
                head
            },
            expected_diff: SnapshotDiff {
                forms_removed: ids(&["sf.query.select"]),
                forms_lost: ids(&["sf.query.select"]),
                ..SnapshotDiff::default()
            },
        },
    ];
    for test_case in test_cases {
        let diff: SnapshotDiff = diff_snapshots(
            &base(),
            &(test_case.head)(base()),
            &listed_today(),
            (Some(&listed_today()), None),
        );
        assert_eq!(
            (&diff, diff_fails(&diff)),
            (&test_case.expected_diff, test_case.fails),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_base_without_receipt_verdicts_when_diffing_then_no_contradiction_is_new() {
    let test_cases = [
        BaseDiffTestCase {
            description: "every head contradiction is existing against a base from before receipt contradictions were tracked",
            base: |base| Snapshot {
                receipt_contradictions: None,
                ..base
            },
            head: |head| Snapshot {
                receipt_contradictions: Some(BTreeSet::from(["retired-1".to_owned()])),
                ..head
            },
            expected_diff: SnapshotDiff {
                receipts_still_contradicted: ids(&["retired-1"]),
                unlisted_receipts_contradicted: ids(&["retired-1"]),
                ..SnapshotDiff::default()
            },
        },
        BaseDiffTestCase {
            description: "a head from before receipt contradictions were tracked lists no receipts at all",
            base: |base| base,
            head: |head| Snapshot {
                receipt_contradictions: None,
                unjudged_receipts: None,
                ..head
            },
            expected_diff: SnapshotDiff::default(),
        },
    ];
    for test_case in test_cases {
        let diff: SnapshotDiff = diff_snapshots(
            &(test_case.base)(base()),
            &(test_case.head)(base()),
            &listed_today(),
            (Some(&listed_today()), None),
        );
        assert_eq!(diff, test_case.expected_diff, "{}", test_case.description);
    }
}

#[test]
fn given_receipts_the_parser_contradicts_when_diffing_then_only_listed_ones_pass_and_the_list_only_shrinks()
 {
    let test_cases = [
        DisagreementTestCase {
            description: "a documented case accepted against its syntax error, before and now, unlisted",
            both: documented_false_accept,
            listed: listed_today,
            target: listed_today,
            expected_diff: SnapshotDiff {
                unlisted_syntax_errors_accepted: ids(&["sf.query.select.k4"]),
                ..SnapshotDiff::default()
            },
        },
        DisagreementTestCase {
            description: "the same case listed, here and on the target branch",
            both: documented_false_accept,
            listed: listing_k4,
            target: listing_k4,
            expected_diff: SnapshotDiff::default(),
        },
        DisagreementTestCase {
            description: "the same case listed here but not on the target branch",
            both: documented_false_accept,
            listed: listing_k4,
            target: listed_today,
            expected_diff: SnapshotDiff {
                disagreements_added: ids(&["sf.query.select.k4"]),
                ..SnapshotDiff::default()
            },
        },
        DisagreementTestCase {
            description: "a refused case no obligation judges any more, listed as another receipt",
            both: |mut snapshot| {
                snapshot.refused_cases.clear();
                snapshot.receipt_contradictions =
                    Some(BTreeSet::from(["sf.query.with.k2".to_owned()]));
                snapshot
            },
            listed: || ReceiptDisagreements {
                other_receipts_contradicted: BTreeSet::from(["sf.query.with.k2".to_owned()]),
                ..ReceiptDisagreements::default()
            },
            target: listed_today,
            expected_diff: SnapshotDiff {
                receipts_still_contradicted: ids(&["sf.query.with.k2"]),
                ..SnapshotDiff::default()
            },
        },
        DisagreementTestCase {
            description: "a listed case the parser now rejects, as Snowflake did",
            both: |snapshot| snapshot,
            listed: listing_k4,
            target: listing_k4,
            expected_diff: SnapshotDiff {
                disagreements_resolved: ids(&["sf.query.select.k4"]),
                ..SnapshotDiff::default()
            },
        },
        DisagreementTestCase {
            description: "a case Snowflake parsed, refused before and now, unlisted",
            both: |snapshot| snapshot,
            listed: ReceiptDisagreements::default,
            target: listed_today,
            expected_diff: SnapshotDiff {
                unlisted_parsed_cases_refused: ids(&["sf.query.with.k2"]),
                ..SnapshotDiff::default()
            },
        },
        DisagreementTestCase {
            description: "a receipt no obligation judges, contradicted before and now, unlisted",
            both: |snapshot| Snapshot {
                receipt_contradictions: Some(BTreeSet::from(["retired-1".to_owned()])),
                ..snapshot
            },
            listed: listed_today,
            target: listed_today,
            expected_diff: SnapshotDiff {
                unlisted_receipts_contradicted: ids(&["retired-1"]),
                receipts_still_contradicted: ids(&["retired-1"]),
                ..SnapshotDiff::default()
            },
        },
        DisagreementTestCase {
            description: "the same receipt listed",
            both: |snapshot| Snapshot {
                receipt_contradictions: Some(BTreeSet::from(["retired-1".to_owned()])),
                ..snapshot
            },
            listed: listing_retired,
            target: listing_retired,
            expected_diff: SnapshotDiff {
                receipts_still_contradicted: ids(&["retired-1"]),
                ..SnapshotDiff::default()
            },
        },
    ];
    for test_case in test_cases {
        let diff: SnapshotDiff = diff_snapshots(
            &(test_case.both)(base()),
            &(test_case.both)(base()),
            &(test_case.listed)(),
            (Some(&(test_case.target)()), None),
        );
        assert_eq!(diff, test_case.expected_diff, "{}", test_case.description);
    }
}

#[test]
fn given_a_reject_receipt_whose_case_was_removed_when_diffing_then_only_a_listed_reason_passes() {
    let test_cases = [
        RemovedCaseTestCase {
            description: "a syntax-error receipt whose case the target branch had, now without it, unlisted",
            head: reject_case_removed,
            target: |target| target,
            listed: listed_today,
            expected_removed: vec!["sf.query.select.k5"],
        },
        RemovedCaseTestCase {
            description: "the same removal listed with a reason",
            head: reject_case_removed,
            target: |target| target,
            listed: || removal_listed("the parser accepts it until the follow-up refuses it"),
            expected_removed: vec![],
        },
        RemovedCaseTestCase {
            description: "the same removal listed with a blank reason",
            head: reject_case_removed,
            target: |target| target,
            listed: || removal_listed("  "),
            expected_removed: vec!["sf.query.select.k5"],
        },
        RemovedCaseTestCase {
            description: "a syntax-error receipt the target branch already had no case for",
            head: reject_case_removed,
            target: reject_case_removed,
            listed: listed_today,
            expected_removed: vec![],
        },
        RemovedCaseTestCase {
            description: "a case the target branch judged, gone and its receipt adopted, unlisted",
            head: adopting_k3,
            target: |target| target,
            listed: listed_today,
            expected_removed: vec!["sf.query.select.k3"],
        },
        RemovedCaseTestCase {
            description: "the same adoption listed with a reason",
            head: adopting_k3,
            target: |target| target,
            listed: k3_removal_listed,
            expected_removed: vec![],
        },
        RemovedCaseTestCase {
            description: "a row the target branch already adopted, which judged no case for it",
            head: adopting_k3,
            target: adopting_k3,
            listed: listed_today,
            expected_removed: vec![],
        },
        RemovedCaseTestCase {
            description: "a target baseline from before removals were tracked checks nothing",
            head: reject_case_removed,
            target: |target| Snapshot {
                orphaned_refusals: None,
                ..target
            },
            listed: listed_today,
            expected_removed: vec![],
        },
    ];
    for test_case in test_cases {
        let target: Snapshot = (test_case.target)(base());
        let diff: SnapshotDiff = diff_snapshots(
            &base(),
            &(test_case.head)(base()),
            &(test_case.listed)(),
            (Some(&(test_case.listed)()), Some(&target)),
        );
        assert_eq!(
            (diff.reject_cases_removed.clone(), diff_fails(&diff)),
            (
                ids(&test_case.expected_removed),
                !test_case.expected_removed.is_empty()
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_baseline_re_recorded_lower_when_diffing_against_the_target_then_each_loss_needs_a_reason()
 {
    let test_cases = [
        TargetLossTestCase {
            description: "a form the target claims, lost and re-recorded without a reason",
            head: select_lost,
            listed: listed_today,
            expected_forms: vec!["sf.query.select"],
            expected_obligations: vec!["sf.query.select.o001"],
            expected_stale: vec![],
        },
        TargetLossTestCase {
            description: "the same loss with a lost_forms reason",
            head: select_lost,
            listed: || ReceiptDisagreements {
                lost_forms: BTreeMap::from([(
                    "sf.query.select".to_owned(),
                    "its page moved".to_owned(),
                )]),
                ..listed_today()
            },
            expected_forms: vec![],
            expected_obligations: vec![],
            expected_stale: vec![],
        },
        TargetLossTestCase {
            description: "an obligation retired from the head while its form stays verified",
            head: |head| {
                let mut head: Snapshot = Snapshot {
                    required_obligations: Some(BTreeSet::new()),
                    ..head
                };
                head.satisfied_obligations.clear();
                head
            },
            listed: listed_today,
            expected_forms: vec![],
            expected_obligations: vec![],
            expected_stale: vec![],
        },
        TargetLossTestCase {
            description: "an excluded form the target claims, unverified on the head",
            head: |mut head| {
                head.forms
                    .insert("sf.query.select.top".to_owned(), FormState::Unverified);
                head
            },
            listed: listed_today,
            expected_forms: vec!["sf.query.select.top"],
            expected_obligations: vec![],
            expected_stale: vec![],
        },
        TargetLossTestCase {
            description: "a form the target claims, missing from the head's catalogue",
            head: |mut head| {
                head.forms.remove("sf.query.select");
                head
            },
            listed: listed_today,
            expected_forms: vec!["sf.query.select"],
            expected_obligations: vec![],
            expected_stale: vec![],
        },
        TargetLossTestCase {
            description: "a form the target claims, absent from the head's documentation",
            head: |mut head| {
                head.forms
                    .insert("sf.query.select".to_owned(), FormState::Absent);
                head
            },
            listed: listed_today,
            expected_forms: vec!["sf.query.select"],
            expected_obligations: vec![],
            expected_stale: vec![],
        },
        TargetLossTestCase {
            description: "a lost_forms reason left for a form the head claims again, or has not",
            head: |head| head,
            listed: || ReceiptDisagreements {
                lost_forms: BTreeMap::from([
                    ("sf.query.select".to_owned(), "its page moved".to_owned()),
                    ("sf.query.gone".to_owned(), "its page moved".to_owned()),
                    ("sf.query.with".to_owned(), "its page moved".to_owned()),
                ]),
                ..listed_today()
            },
            expected_forms: vec![],
            expected_obligations: vec![],
            expected_stale: vec!["sf.query.gone", "sf.query.select"],
        },
        TargetLossTestCase {
            description: "a head read from a file, whose required obligations are unknown",
            head: |mut head| {
                head.satisfied_obligations.clear();
                head
            },
            listed: listed_today,
            expected_forms: vec![],
            expected_obligations: vec!["sf.query.select.o001"],
            expected_stale: vec![],
        },
    ];
    for test_case in test_cases {
        let head: Snapshot = (test_case.head)(base());
        let diff: SnapshotDiff = diff_snapshots(
            &head,
            &head,
            &(test_case.listed)(),
            (Some(&listed_today()), Some(&base())),
        );
        let lost: bool = !test_case.expected_forms.is_empty()
            || !test_case.expected_obligations.is_empty()
            || !test_case.expected_stale.is_empty();
        assert_eq!(
            (
                diff.forms_lost_from_target.clone(),
                diff.obligations_lost_from_target.clone(),
                diff.lost_forms_stale.clone(),
                diff_fails(&diff)
            ),
            (
                ids(&test_case.expected_forms),
                ids(&test_case.expected_obligations),
                ids(&test_case.expected_stale),
                lost
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_baseline_without_orphaned_refusals_when_diffing_then_it_fails_naming_the_field() {
    let test_cases = [
        BaselineFieldTestCase {
            description: "a baseline that lists its orphans",
            committed: |base| base,
            expected_missing: vec![],
        },
        BaselineFieldTestCase {
            description: "a baseline that lists no orphans, an empty list",
            committed: |base| Snapshot {
                orphaned_refusals: Some(BTreeSet::new()),
                ..base
            },
            expected_missing: vec![],
        },
        BaselineFieldTestCase {
            description: "a baseline without the field, so the orphan guard would be off",
            committed: |base| Snapshot {
                orphaned_refusals: None,
                ..base
            },
            expected_missing: vec!["orphaned_refusals"],
        },
        BaselineFieldTestCase {
            description: "a baseline without every adopted row, so adoptions of judged cases pass",
            committed: |base| Snapshot {
                adopted_rows: None,
                ..base
            },
            expected_missing: vec!["adopted_rows"],
        },
    ];
    for test_case in test_cases {
        let diff: SnapshotDiff = diff_snapshots(
            &(test_case.committed)(base()),
            &base(),
            &listed_today(),
            (Some(&listed_today()), None),
        );
        assert_eq!(
            (diff.baseline_fields_missing.clone(), diff_fails(&diff)),
            (
                ids(&test_case.expected_missing),
                !test_case.expected_missing.is_empty()
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_rows_adopted_as_former_orphans_when_diffing_then_only_orphans_of_the_target_pass() {
    let test_cases = [
        FormerOrphanTestCase {
            description: "a row adopting an orphan the target branch lists",
            head: adopting_k5,
            target: reject_case_removed,
            expected_unproven: vec![],
        },
        FormerOrphanTestCase {
            description: "a row the target branch already adopted",
            head: adopting_k5,
            target: adopting_k5,
            expected_unproven: vec![],
        },
        FormerOrphanTestCase {
            description: "a row marked former_orphan whose receipt the target branch never listed",
            head: adopting_k5,
            target: |target| target,
            expected_unproven: vec!["sf.query.select.k5"],
        },
    ];
    for test_case in test_cases {
        let target: Snapshot = (test_case.target)(base());
        let diff: SnapshotDiff = diff_snapshots(
            &(test_case.head)(base()),
            &(test_case.head)(base()),
            &listed_today(),
            (Some(&listed_today()), Some(&target)),
        );
        assert_eq!(
            (diff.former_orphans_unproven.clone(), diff_fails(&diff)),
            (
                ids(&test_case.expected_unproven),
                !test_case.expected_unproven.is_empty()
            ),
            "{}",
            test_case.description
        );
    }
}
