use sqlbabel_compare::values::main::canonical_rows::canonical_rows;
use sqlbabel_compare::values::models::CanonicalValue;

use crate::replay::main::replay_effect::replay_effect;
use crate::replay::main::replay_on_engine::replay_on_engine;
use crate::replay::main::replay_with_input::replay_with_input;
use crate::replay::models::{ReplaySettings, ReplayedStatement};
use crate::results::main::content_sha256::content_sha256;
use crate::reverse::_helpers::file_input::copy_input;
use crate::verify::tests::helpers::{
    DUPLICATE_KEY, NOT_A_NUMBER, ORDERED_ROWS, SELECT_ROWS, TAMPERED_ADD_COLUMN, TAMPERED_INSERT,
    TAMPERED_RETURNING, TWO_ERRORS, effect_round_trip, receipt_count_changed,
    receipt_errors_foreign_key_violation, receipt_errors_invalid_reference,
    receipt_errors_unique_violation, receipt_no_result_set, receipt_normalisation_added,
    receipt_parameters_edited, receipt_probe_dropped, receipt_probes_edited,
    receipt_raised_invalid_reference, receipt_raised_unique_violation, receipt_returned_changed,
    receipt_returned_dropped, receipt_returned_swapped, receipt_setup_edited,
    receipt_shows_no_change, receipt_statements_edited, untouched, zone,
};
use crate::verify::tests::test_types::{
    CopyInputTestCase, EffectTestCase, ExportTestCase, SessionIsolationTestCase, UnsignedTestCase,
};

#[test]
fn given_a_staged_csv_when_copying_then_only_the_verified_disposable_file_is_readable() {
    let test_cases = [
        CopyInputTestCase {
            description: "parenthesized options",
            options: "(FORMAT CSV, HEADER TRUE)",
            expected_count: 3,
        },
        CopyInputTestCase {
            description: "legacy options",
            options: "WITH DELIMITER ',' CSV HEADER",
            expected_count: 3,
        },
    ];
    let settings = ReplaySettings {
        time_zone: "UTC".to_owned(),
        null_order: "nulls_last".to_owned(),
    };
    for test_case in test_cases {
        let dir = tempfile::tempdir().expect("temporary directory");
        let fixtures = dir.path().join("fixtures");
        std::fs::create_dir(&fixtures).expect("create fixtures directory");
        let csv = b"id,name\n1,\"a\nb\"\n2,\"c\"\"d\"\n3,z\n";
        let name = format!("{}.csv", content_sha256(csv));
        let original = fixtures.join(&name);
        std::fs::write(&original, csv).expect("write fixture");
        let volume = format!("/Volumes/data/docs/files/{name}");
        let source = [format!("COPY items FROM '{volume}' {}", test_case.options)];
        let target = [format!(
            "INSERT INTO `items` SELECT c0, c1 FROM read_files('{volume}', format => 'csv')"
        )];
        let results = dir.path().join("results");
        let (statement, file) = copy_input(&source, &target, &results)
            .expect("verified fixture")
            .expect(test_case.description);
        std::fs::write(&original, b"id,label\n4,plum\n").expect("change original");
        assert!(
            copy_input(&source, &target, &results)
                .expect_err("digest changed")
                .contains("digest mismatch")
        );
        let setup = ["CREATE TABLE items (id INT PRIMARY KEY, label VARCHAR NOT NULL, CHECK ((id = 1 AND label = 'a\nb') OR (id = 2 AND label = 'c\"d') OR (id = 3 AND label = 'z')))".to_owned()];
        let blocked = format!(
            "COPY items FROM '{}' (FORMAT CSV, HEADER TRUE)",
            original.to_string_lossy().replace('\'', "''")
        );
        let replay = replay_with_input(
            (&setup, &[statement, blocked]),
            (&[], &[]),
            &settings,
            Some(&file),
        )
        .expect(test_case.description);
        assert!(
            matches!(replay.outcomes.as_slice(), [ReplayedStatement::Counted(n), ReplayedStatement::Raised(reason)] if *n == test_case.expected_count && reason.contains("disabled")),
            "{}: {:?}",
            test_case.description,
            replay.outcomes
        );
    }
}

#[test]
fn given_unrepresentable_returning_when_replaying_then_export_failure_stops_the_case() {
    let test_cases = [
        ExportTestCase {
            description: "nested unsigned result before execution",
            returning: "[i::UHUGEINT]",
            expected_error: "nested UHUGEINT",
        },
        ExportTestCase {
            description: "wide integer after execution",
            returning: "repeat('9', 90)::BIGNUM",
            expected_error: "BIGNUM exceeds comparison range",
        },
    ];
    let settings = ReplaySettings {
        time_zone: "UTC".to_owned(),
        null_order: "nulls_last".to_owned(),
    };
    for test_case in test_cases {
        let setup = ["CREATE TABLE t(i INTEGER)".to_owned()];
        let statements = [
            format!("INSERT INTO t VALUES (1) RETURNING {}", test_case.returning),
            "SELECT count(*) FROM t".to_owned(),
        ];
        let error =
            replay_effect((&setup, &statements, &[]), &settings).expect_err(test_case.description);
        assert!(
            error.contains(test_case.expected_error),
            "{}: {error}",
            test_case.description
        );
    }
}

#[test]
fn given_unsigned_high_bits_when_replaying_then_signed_wraps_do_not_match() {
    let test_cases = [
        UnsignedTestCase {
            description: "the high bit alone is not the signed minimum",
            digits: "170141183460469231731687303715884105728",
            signed: i128::MIN,
            expected_value: 1_u128 << 127,
        },
        UnsignedTestCase {
            description: "all bits set is not minus one",
            digits: "340282366920938463463374607431768211455",
            signed: -1,
            expected_value: u128::MAX,
        },
    ];
    let settings = ReplaySettings {
        time_zone: "UTC".to_owned(),
        null_order: "nulls_last".to_owned(),
    };
    for test_case in test_cases {
        let probe = format!(
            "SELECT '{}'::UHUGEINT AS a, NULL::UHUGEINT AS c, -1::HUGEINT AS d",
            test_case.digits
        );
        let signed = format!(
            "SELECT '{}'::HUGEINT AS a, NULL::HUGEINT AS c, -1::HUGEINT AS d",
            test_case.signed
        );
        let query = |sql: &str| replay_on_engine((&[], sql), None, &settings).expect("query runs");
        let rows = canonical_rows(&query(&probe)).expect("unsigned rows decode");
        assert_ne!(
            rows,
            canonical_rows(&query(&signed)).expect("signed rows decode"),
            "{}",
            test_case.description
        );
        assert_eq!(
            rows,
            vec![vec![
                CanonicalValue::WideInteger(test_case.expected_value.to_string()),
                CanonicalValue::Null,
                CanonicalValue::Number {
                    unscaled: -1,
                    scale: 0
                }
            ]],
            "{}",
            test_case.description
        );
        let probes = [probe];
        let effect = replay_effect((&[], &probes, &probes), &settings).expect("effect runs");
        for result in [
            &effect.before[0],
            effect.returned[0].as_ref().expect("statement returns rows"),
            &effect.after[0],
        ] {
            assert_eq!(
                canonical_rows(result).expect("rows decode"),
                rows,
                "{}",
                test_case.description
            );
        }
    }
}

#[test]
fn given_effect_receipts_when_verifying_then_only_a_fresh_receipt_the_replay_matches_passes() {
    let test_cases = [
        EffectTestCase {
            description: "a counted statement whose receipt and replay agree passes",
            tampered: TAMPERED_INSERT,
            tampering: untouched,
            dropping: false,
            expected_verdict: "passed",
            expected_reason: "",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a statement whose returned rows and table effect both match passes",
            tampered: TAMPERED_RETURNING,
            tampering: untouched,
            dropping: false,
            expected_verdict: "passed",
            expected_reason: "",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "returned rows that differ fail, though the table effect matches",
            tampered: TAMPERED_RETURNING,
            tampering: receipt_returned_changed,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "statement 1: the rows it returned",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a SELECT whose rows match the receipt passes",
            tampered: SELECT_ROWS,
            tampering: untouched,
            dropping: false,
            expected_verdict: "passed",
            expected_reason: "",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a SELECT whose rows differ from the receipt fails",
            tampered: SELECT_ROWS,
            tampering: receipt_returned_changed,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "statement 1: the rows it returned",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "rows a case compares in order pass in that order",
            tampered: ORDERED_ROWS,
            tampering: untouched,
            dropping: false,
            expected_verdict: "passed",
            expected_reason: "",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "rows a case compares in order fail with two swapped, as a DESCRIBE listing two columns swapped",
            tampered: ORDERED_ROWS,
            tampering: receipt_returned_swapped,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "statement 1: the rows it returned",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "rows a case compares as a bag pass in another order",
            tampered: SELECT_ROWS,
            tampering: receipt_returned_swapped,
            dropping: false,
            expected_verdict: "passed",
            expected_reason: "",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt declaring how it wrote names in rows a case does not record is stale",
            tampered: TAMPERED_INSERT,
            tampering: receipt_normalisation_added,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "says how it wrote the names",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt without the rows a case records is stale",
            tampered: TAMPERED_RETURNING,
            tampering: receipt_returned_dropped,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "omits the rows statement 1 returned",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt saying a row-returning statement returned no result set cannot hide its rows: DuckDB's rows fail it",
            tampered: TAMPERED_RETURNING,
            tampering: receipt_no_result_set,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "DuckDB returned rows",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt saying a statement returned no result set in a case not recording rows is stale",
            tampered: TAMPERED_INSERT,
            tampering: receipt_no_result_set,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "returned no result set, which only",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a statement DuckDB reports no count for passes when the source reports none",
            tampered: TAMPERED_ADD_COLUMN,
            tampering: untouched,
            dropping: false,
            expected_verdict: "passed",
            expected_reason: "",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a converter that drops the statement leaves the state the receipt shows changing",
            tampered: TAMPERED_ADD_COLUMN,
            tampering: untouched,
            dropping: true,
            expected_verdict: "failed",
            expected_reason: "probe 1 after the statements",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt naming other statements is stale",
            tampered: TAMPERED_INSERT,
            tampering: receipt_statements_edited,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "stale effect receipt: it names statements",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt naming another setup is stale",
            tampered: TAMPERED_INSERT,
            tampering: receipt_setup_edited,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "stale effect receipt: it names setup",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt naming other session parameters is stale",
            tampered: TAMPERED_INSERT,
            tampering: receipt_parameters_edited,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "stale effect receipt: it names session parameters",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt naming other probes is stale",
            tampered: TAMPERED_INSERT,
            tampering: receipt_probes_edited,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "stale effect receipt: it names probes",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt with a probe fewer than the case fails",
            tampered: TAMPERED_INSERT,
            tampering: receipt_probe_dropped,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "records 0 probes for 1",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "an affected-row count DuckDB does not reproduce fails",
            tampered: TAMPERED_INSERT,
            tampering: receipt_count_changed,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "affected 2 rows, DuckDB 1",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt whose state does not change proves no effect",
            tampered: TAMPERED_INSERT,
            tampering: receipt_shows_no_change,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "proves no effect",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "two statements both engines reject: the second's errors are compared too, and differ in kind",
            tampered: TWO_ERRORS,
            tampering: untouched,
            dropping: false,
            expected_verdict: "passed",
            expected_reason: "",
            expected_error_check: "kind_mismatch",
        },
    ];
    for test_case in test_cases {
        let verdicts = effect_round_trip(
            (test_case.tampering, test_case.tampered),
            test_case.dropping,
        );
        let (_, verdict, reason, error_check) = verdicts
            .iter()
            .find(|(reference, _, _, _)| reference == test_case.tampered)
            .expect("the tampered case is judged");
        assert_eq!(
            (
                verdict.as_str(),
                reason.contains(test_case.expected_reason),
                error_check.as_str()
            ),
            (
                test_case.expected_verdict,
                true,
                test_case.expected_error_check
            ),
            "{}: {reason}",
            test_case.description
        );
        let declared = verdicts
            .iter()
            .find(|(reference, _, _, _)| reference.ends_with("#declared_unchanged"))
            .expect("the case declaring no change is judged");
        assert_eq!(
            (
                declared.1.as_str(),
                declared.2.contains("declares its statements leave")
            ),
            ("failed", true),
            "{}: a case declaring no change whose statement changes the state fails: {}",
            test_case.description,
            declared.2
        );
    }
}

#[test]
fn given_postgres_constraint_errors_when_verifying_then_none_matches_without_a_duckdb_error_of_its_kind()
 {
    let test_cases = [
        EffectTestCase {
            description: "a recorded duplicate key where DuckDB completes the statement fails",
            tampered: TAMPERED_INSERT,
            tampering: receipt_raised_unique_violation,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "the source engine raised an error, but DuckDB completed it",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a recorded duplicate key where DuckDB raises a Conversion Error differs in kind",
            tampered: NOT_A_NUMBER,
            tampering: receipt_errors_unique_violation,
            dropping: false,
            expected_verdict: "passed",
            expected_reason: "",
            expected_error_check: "kind_mismatch",
        },
        EffectTestCase {
            description: "a recorded invalid reference where DuckDB completes the statement fails",
            tampered: TAMPERED_INSERT,
            tampering: receipt_raised_invalid_reference,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "the source engine raised an error, but DuckDB completed it",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a recorded invalid reference, a compilation error, where DuckDB raises a Conversion Error differs in kind",
            tampered: NOT_A_NUMBER,
            tampering: receipt_errors_invalid_reference,
            dropping: false,
            expected_verdict: "passed",
            expected_reason: "",
            expected_error_check: "kind_mismatch",
        },
        EffectTestCase {
            description: "a recorded foreign key violation, which no kind maps, is unknown beside DuckDB's Constraint Error",
            tampered: DUPLICATE_KEY,
            tampering: receipt_errors_foreign_key_violation,
            dropping: false,
            expected_verdict: "passed",
            expected_reason: "",
            expected_error_check: "unknown_snowflake_error",
        },
        EffectTestCase {
            description: "a recorded duplicate key beside DuckDB's Constraint Error reaches the kind, which no test rule declares",
            tampered: DUPLICATE_KEY,
            tampering: receipt_errors_unique_violation,
            dropping: false,
            expected_verdict: "passed",
            expected_reason: "",
            expected_error_check: "undeclared",
        },
    ];
    for test_case in test_cases {
        let verdicts = effect_round_trip(
            (test_case.tampering, test_case.tampered),
            test_case.dropping,
        );
        let (_, verdict, reason, error_check) = verdicts
            .iter()
            .find(|(reference, _, _, _)| reference == test_case.tampered)
            .expect("the tampered case is judged");
        assert_eq!(
            (
                verdict.as_str(),
                reason.contains(test_case.expected_reason),
                error_check.as_str()
            ),
            (
                test_case.expected_verdict,
                true,
                test_case.expected_error_check
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_an_effect_case_setting_the_zone_when_replaying_then_later_cases_and_queries_keep_the_default()
 {
    let test_cases = [
        SessionIsolationTestCase {
            description: "a zone SET in one effect case reaches neither the next effect case nor a query",
            statements: &["SET TimeZone = 'America/New_York'"],
            expected_own_zone: "America/New_York",
            expected_later_zone: "UTC",
        },
        SessionIsolationTestCase {
            description: "a SET followed by a SELECT, as set_config converts, reaches neither either",
            statements: &["SET TimeZone = 'Asia/Tokyo'; SELECT 'Asia/Tokyo' AS set_config"],
            expected_own_zone: "Asia/Tokyo",
            expected_later_zone: "UTC",
        },
    ];
    let settings = ReplaySettings {
        time_zone: "UTC".to_owned(),
        null_order: "nulls_last_on_asc_first_on_desc".to_owned(),
    };
    let probe = ["SELECT current_setting('TimeZone') AS zone".to_owned()];
    for test_case in test_cases {
        let statements: Vec<String> = test_case
            .statements
            .iter()
            .map(|statement| (*statement).to_owned())
            .collect();
        let own = replay_effect((&[], &statements, &probe), &settings).expect("the case replays");
        let later = replay_effect((&[], &[], &probe), &settings).expect("the next case replays");
        let query = replay_on_engine((&[], &probe[0]), None, &settings).expect("the query runs");
        assert_eq!(
            (zone(&own.after[0]), zone(&later.after[0]), zone(&query)),
            (
                test_case.expected_own_zone.to_owned(),
                test_case.expected_later_zone.to_owned(),
                test_case.expected_later_zone.to_owned()
            ),
            "{}",
            test_case.description
        );
    }
}
