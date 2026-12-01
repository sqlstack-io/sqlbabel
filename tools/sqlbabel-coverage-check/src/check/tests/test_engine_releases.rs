use crate::check::_helpers::receipts::case_result;
use crate::check::models::{LocalVerdict, Reason};
use crate::check::tests::helpers::{SETUP, case_line, release_receipt};
use crate::check::tests::test_types::EngineReleaseTestCase;
use crate::formats::_helpers::dialect::{set_dialect, snowflake};
use crate::formats::models::{Case, Dialect, Receipt};

#[test]
fn given_receipts_from_several_releases_when_pinned_then_releases_from_floor_to_pin_count_and_the_newest_decides()
 {
    let test_cases = [
        EngineReleaseTestCase {
            description: "a receipt from an earlier release of the pin's year counts",
            receipts: &[("accepted", "2027.3")],
            floor: None,
            expected_phase: Some("Accepted"),
            expected_reason: None,
            expected_note: (&[], &[], None),
        },
        EngineReleaseTestCase {
            description: "a receipt from the year before the pin counts, as releases order by year then number",
            receipts: &[("accepted", "2026.47")],
            floor: None,
            expected_phase: Some("Accepted"),
            expected_reason: None,
            expected_note: (&[], &[], None),
        },
        EngineReleaseTestCase {
            description: "a receipt newer than the pin is set aside and named, and the case has no counted receipt",
            receipts: &[("accepted", "2027.5")],
            floor: None,
            expected_phase: None,
            expected_reason: Some(Reason::StaleReceipt),
            expected_note: (&["2027.5"], &[], None),
        },
        EngineReleaseTestCase {
            description: "a receipt newer than the pin cannot disagree with the counted ones",
            receipts: &[("syntax_error", "2027.5"), ("accepted", "2027.3")],
            floor: None,
            expected_phase: Some("Accepted"),
            expected_reason: None,
            expected_note: (&["2027.5"], &[], None),
        },
        EngineReleaseTestCase {
            description: "a floor drops exactly the releases before it",
            receipts: &[("syntax_error", "2026.45"), ("accepted", "2026.47")],
            floor: Some("2026.46"),
            expected_phase: Some("Accepted"),
            expected_reason: None,
            expected_note: (&[], &["2026.45"], None),
        },
        EngineReleaseTestCase {
            description: "a floor at a release keeps it",
            receipts: &[("accepted", "2026.47")],
            floor: Some("2026.47"),
            expected_phase: Some("Accepted"),
            expected_reason: None,
            expected_note: (&[], &[], None),
        },
        EngineReleaseTestCase {
            description: "two counted releases agreeing settle no change",
            receipts: &[("accepted", "2026.47"), ("accepted", "2027.1")],
            floor: None,
            expected_phase: Some("Accepted"),
            expected_reason: None,
            expected_note: (&[], &[], None),
        },
        EngineReleaseTestCase {
            description: "a newer release disagreeing decides, and the release it changed in is named",
            receipts: &[
                ("syntax_error", "2026.45"),
                ("accepted", "2026.47"),
                ("accepted", "2027.1"),
            ],
            floor: None,
            expected_phase: Some("Accepted"),
            expected_reason: None,
            expected_note: (&[], &[], Some("2026.47")),
        },
    ];
    let accepted = || LocalVerdict::Accepted {
        opaque: false,
        tree_sha256: None,
    };
    for test_case in test_cases {
        set_dialect(Dialect {
            engine_pin: Some("2027.4".to_owned()),
            engine_floor: test_case.floor.map(str::to_owned),
            ..snowflake()
        });
        let line: String = case_line("select-17", "sf.query.select.o001", "SELECT 17", &[SETUP]);
        let case: Case = serde_json::from_str(&line).expect("case");
        let receipts: Vec<Receipt> = test_case
            .receipts
            .iter()
            .map(|(phase, version)| release_receipt(&line, phase, version))
            .collect();
        let borrowed: Vec<&Receipt> = receipts.iter().collect();
        let result = case_result(&case, &borrowed, &borrowed, accepted());
        let (above, below, changed) = test_case.expected_note;
        assert_eq!(
            (
                result.phase.map(|phase| format!("{phase:?}")),
                result.reason,
                result
                    .releases
                    .above_pin
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
                result
                    .releases
                    .below_floor
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
                result.releases.changed_in.as_deref(),
            ),
            (
                test_case.expected_phase.map(str::to_owned),
                test_case.expected_reason,
                above.to_vec(),
                below.to_vec(),
                changed,
            ),
            "{}",
            test_case.description
        );
    }
    set_dialect(snowflake());
}
