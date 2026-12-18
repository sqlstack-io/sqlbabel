//! DuckDB cases verified against BigQuery's recording of their conversion: only equal rows, agreeing errors or a relied divergence's own error pass or diverge.

use crate::bigquery::profile::main::bigquery_evidence::bigquery_evidence;
use crate::bigquery::reverse::constants::RECORDED_DIALECT;
use crate::bigquery::reverse::main::_recorded_script::recorded_script;
use crate::bigquery::reverse::tests::helpers::{
    picked, raised, reverse_verdict, rows, script, tag,
};
use crate::bigquery::reverse::tests::test_types::FixedConversion;
use crate::bigquery::reverse::tests::test_types::{
    PickTestCase, ReverseTestCase, RoundingTestCase, ScriptTestCase,
};
use crate::reverse::types::ReverseTarget;
use crate::verify::models::ErrorCheck;

const ADD: &str = "SELECT x1 + 1 AS r FROM input ORDER BY ordinal";
const OVERFLOW: &str = "SELECT x1 + 9223372036854775807 AS r FROM input ORDER BY ordinal";
const CONVERTED: &str = "SELECT 1 AS r";
const PLAIN: FixedConversion = FixedConversion {
    sql: CONVERTED,
    divergences: &[],
    setup: &[],
};

const INT64_RAISE: FixedConversion = FixedConversion {
    sql: CONVERTED,
    divergences: &["int64_raise"],
    setup: &[],
};
const GUARDED_QUOTE: FixedConversion = FixedConversion {
    sql: "SELECT IF(1 > 0, ERROR('Integer Overflow in INT32\\'s addition'), 1) AS r",
    divergences: &["int64_raise"],
    setup: &[],
};
const CASE_GUARD: FixedConversion = FixedConversion {
    sql: "SELECT IF(1 > 0, ERROR('DuckDB and BigQuery lowercase this character differently; set case_mapping = true under [allow] in sqlbabel.toml to accept BigQuery\\'s result'), 1) AS r",
    divergences: &["case_raise"],
    setup: &[],
};
const CASE_GUARD_MESSAGE: &str = "DuckDB and BigQuery lowercase this character differently; set case_mapping = true under [allow] in sqlbabel.toml to accept BigQuery's result";
const SIZE_RAISE: FixedConversion = FixedConversion {
    sql: CONVERTED,
    divergences: &["size_raise"],
    setup: &[],
};
const REPEAT_TOO_LONG: &str = "Output of REPEAT exceeds max allowed output size of 1048576 bytes";
const WITH_FUNCTION: FixedConversion = FixedConversion {
    sql: "SELECT f(42) AS r",
    divergences: &[],
    setup: &["CREATE TEMP FUNCTION f(x INT64) RETURNS INT64 LANGUAGE js AS 'return x + 1'"],
};
const OTHER_FUNCTION: FixedConversion = FixedConversion {
    sql: "SELECT f(42) AS r",
    divergences: &[],
    setup: &["CREATE TEMP FUNCTION f(x INT64) RETURNS INT64 LANGUAGE js AS 'return x + 2'"],
};
const GUARDED: FixedConversion = FixedConversion {
    sql: "SELECT IF(1 > 0, ERROR('Integer Overflow in INT32 addition'), 1) AS r",
    divergences: &["int64_raise"],
    setup: &[],
};
const GUARDED_SETUP: FixedConversion = FixedConversion {
    sql: "SELECT f(42) AS r",
    divergences: &["int64_raise"],
    setup: &["CREATE TEMP FUNCTION f(x INT64) AS (IF(x > 0, ERROR('Integer Overflow in f'), x))"],
};

#[test]
fn given_a_duckdb_case_and_bigquerys_recording_of_its_conversion_when_verified_then_only_equal_outcomes_pass()
 {
    let test_cases = [
        ReverseTestCase {
            description: "a guard in the converted setup fails even when its error matches a relied divergence",
            query: ADD,
            expected_divergence: None,
            recorded: GUARDED_SETUP,
            verified: GUARDED_SETUP,
            answer: Some(raised("Integer Overflow in f")),
            expected_verdict: "failed",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "BigQuery's rows equal DuckDB's",
            query: ADD,
            expected_divergence: None,
            recorded: PLAIN,
            verified: PLAIN,
            answer: Some(rows("43")),
            expected_verdict: "passed",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "one BigQuery value differs",
            query: ADD,
            expected_divergence: None,
            recorded: PLAIN,
            verified: PLAIN,
            answer: Some(rows("44")),
            expected_verdict: "failed",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "nothing is recorded",
            query: ADD,
            expected_divergence: None,
            recorded: PLAIN,
            verified: PLAIN,
            answer: None,
            expected_verdict: "pending",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "the conversion's own guard raised where DuckDB returned rows, though its text starts like the relied divergence's error",
            query: ADD,
            expected_divergence: None,
            recorded: GUARDED,
            verified: GUARDED,
            answer: Some(raised("Integer Overflow in INT32 addition")),
            expected_verdict: "failed",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "the conversion's own guard raised the error of the divergence the case expects",
            query: ADD,
            expected_divergence: Some("case_raise"),
            recorded: CASE_GUARD,
            verified: CASE_GUARD,
            answer: Some(raised(CASE_GUARD_MESSAGE)),
            expected_verdict: "diverged",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "the conversion's own guard raised a divergence's error that the case does not expect",
            query: ADD,
            expected_divergence: None,
            recorded: CASE_GUARD,
            verified: CASE_GUARD,
            answer: Some(raised(CASE_GUARD_MESSAGE)),
            expected_verdict: "failed",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "the case expects a divergence the conversion does not rely on, so its guard's raise fails",
            query: ADD,
            expected_divergence: Some("int64_raise"),
            recorded: CASE_GUARD,
            verified: CASE_GUARD,
            answer: Some(raised(CASE_GUARD_MESSAGE)),
            expected_verdict: "failed",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "the conversion's own guard raised a text holding a quote, which the converted SQL escapes",
            query: ADD,
            expected_divergence: None,
            recorded: GUARDED_QUOTE,
            verified: GUARDED_QUOTE,
            answer: Some(raised("Integer Overflow in INT32's addition")),
            expected_verdict: "failed",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "BigQuery raised the error of a divergence the conversion relies on",
            query: ADD,
            expected_divergence: None,
            recorded: INT64_RAISE,
            verified: INT64_RAISE,
            answer: Some(raised("Integer Overflow")),
            expected_verdict: "diverged",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "BigQuery raised where the conversion relies on no divergence",
            query: ADD,
            expected_divergence: None,
            recorded: PLAIN,
            verified: PLAIN,
            answer: Some(raised("Integer Overflow")),
            expected_verdict: "failed",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "BigQuery raised another divergence's error than the one relied on",
            query: ADD,
            expected_divergence: None,
            recorded: INT64_RAISE,
            verified: INT64_RAISE,
            answer: Some(raised("Bad bool value: yes")),
            expected_verdict: "failed",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "an unseeded empty reduction requires the missing first element",
            query: "SELECT list_reduce([]::INTEGER[], lambda a,b: a+b) AS r FROM input",
            expected_divergence: None,
            recorded: PLAIN,
            verified: PLAIN,
            answer: Some(raised("Array index 0 is out of bounds (overflow)")),
            expected_verdict: "passed",
            expected_errors_agree: true,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "a different missing array position cannot explain an empty reduction",
            query: "SELECT list_reduce([]::INTEGER[], lambda a,b: a+b) AS r FROM input",
            expected_divergence: None,
            recorded: PLAIN,
            verified: PLAIN,
            answer: Some(raised("Array index 1 is out of bounds (overflow)")),
            expected_verdict: "passed",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "both engines raised an overflow",
            query: OVERFLOW,
            expected_divergence: None,
            recorded: PLAIN,
            verified: PLAIN,
            answer: Some(raised("Integer Overflow")),
            expected_verdict: "passed",
            expected_errors_agree: true,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "both engines raised, but different kinds of error",
            query: OVERFLOW,
            expected_divergence: None,
            recorded: PLAIN,
            verified: PLAIN,
            answer: Some(raised("Bad bool value: yes")),
            expected_verdict: "passed",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "both engines raised, and BigQuery's error is the relied divergence's own",
            query: OVERFLOW,
            expected_divergence: None,
            recorded: SIZE_RAISE,
            verified: SIZE_RAISE,
            answer: Some(raised(REPEAT_TOO_LONG)),
            expected_verdict: "passed",
            expected_errors_agree: false,
            expected_divergence_raise: true,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "both engines raised errors of one kind, though BigQuery's is a relied divergence's own: they agree",
            query: OVERFLOW,
            expected_divergence: None,
            recorded: INT64_RAISE,
            verified: INT64_RAISE,
            answer: Some(raised("Integer Overflow")),
            expected_verdict: "passed",
            expected_errors_agree: true,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "both engines raised a declared divergence's error the conversion does not rely on",
            query: OVERFLOW,
            expected_divergence: None,
            recorded: PLAIN,
            verified: PLAIN,
            answer: Some(raised(REPEAT_TOO_LONG)),
            expected_verdict: "passed",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "both engines raised where the conversion relies on a divergence, but not its error",
            query: OVERFLOW,
            expected_divergence: None,
            recorded: SIZE_RAISE,
            verified: SIZE_RAISE,
            answer: Some(raised("Bad bool value: yes")),
            expected_verdict: "passed",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "DuckDB raised and BigQuery returned rows",
            query: OVERFLOW,
            expected_divergence: None,
            recorded: PLAIN,
            verified: PLAIN,
            answer: Some(rows("43")),
            expected_verdict: "failed",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "BigQuery's rows for a conversion with setup statements, recorded as one script, equal DuckDB's",
            query: ADD,
            expected_divergence: None,
            recorded: WITH_FUNCTION,
            verified: WITH_FUNCTION,
            answer: Some(rows("43")),
            expected_verdict: "passed",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "a setup statement changed after BigQuery recorded the script, though the query did not",
            query: ADD,
            expected_divergence: None,
            recorded: WITH_FUNCTION,
            verified: OTHER_FUNCTION,
            answer: Some(rows("43")),
            expected_verdict: "pending",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 1,
        },
        ReverseTestCase {
            description: "the query's recording does not answer the same query once setup statements come first",
            query: ADD,
            expected_divergence: None,
            recorded: FixedConversion {
                sql: "SELECT f(42) AS r",
                divergences: &[],
                setup: &[],
            },
            verified: WITH_FUNCTION,
            answer: Some(rows("43")),
            expected_verdict: "pending",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 1,
        },
        ReverseTestCase {
            description: "the conversion changed after BigQuery recorded it",
            query: ADD,
            expected_divergence: None,
            recorded: PLAIN,
            verified: FixedConversion {
                sql: "SELECT 2 AS r",
                divergences: &[],
                setup: &[],
            },
            answer: Some(rows("43")),
            expected_verdict: "pending",
            expected_errors_agree: false,
            expected_divergence_raise: false,
            expected_unreferenced: 1,
        },
    ];
    for test_case in test_cases {
        let (verdict, unreferenced, pending) = reverse_verdict(
            (test_case.query, test_case.expected_divergence),
            (&test_case.recorded, test_case.answer.clone()),
            &test_case.verified,
        );
        assert_eq!(
            tag(&verdict.verdict),
            test_case.expected_verdict,
            "{}: {:?}",
            test_case.description,
            verdict.verdict
        );
        assert_eq!(
            matches!(verdict.error_check, Some(ErrorCheck::Agrees { .. })),
            test_case.expected_errors_agree,
            "{}: {:?}",
            test_case.description,
            verdict.error_check
        );
        assert_eq!(
            matches!(
                verdict.error_check,
                Some(ErrorCheck::DivergenceRaise { .. })
            ),
            test_case.expected_divergence_raise,
            "{}: {:?}",
            test_case.description,
            verdict.error_check
        );
        assert_eq!(
            unreferenced.len(),
            test_case.expected_unreferenced,
            "{}",
            test_case.description
        );
        assert_eq!(
            (pending.source_dialect.as_str(), pending.source_sql.as_str()),
            (RECORDED_DIALECT, script(&test_case.recorded).as_str()),
            "{}",
            test_case.description
        );
        assert_eq!(
            verdict.hash,
            bigquery_evidence().result_key(&verdict.reference, &script(&test_case.verified)),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_conversion_picking_one_rows_value_when_verified_then_each_engines_pick_must_be_a_value_its_group_holds()
 {
    const ROW_CHOICE: FixedConversion = FixedConversion {
        sql: "SELECT ANY_VALUE(1) AS r",
        divergences: &["row_choice"],
        setup: &[],
    };
    let test_cases = [
        PickTestCase {
            description: "any_value's pick is the group's value that is not NULL",
            query: "SELECT any_value(x1) AS r FROM input",
            answer: picked(&[Some("42")]),
            expected_verdict: "passed",
        },
        PickTestCase {
            description: "a value from outside the group is no member",
            query: "SELECT any_value(x1) AS r FROM input",
            answer: picked(&[Some("7")]),
            expected_verdict: "failed",
        },
        PickTestCase {
            description: "any_value returns NULL only for a group holding nothing else",
            query: "SELECT any_value(x1) AS r FROM input",
            answer: picked(&[None]),
            expected_verdict: "failed",
        },
        PickTestCase {
            description: "first may return the NULL its group holds",
            query: "SELECT first(x1) AS r FROM input",
            answer: picked(&[None]),
            expected_verdict: "passed",
        },
        PickTestCase {
            description: "a column beside the pick still compares exactly",
            query: "SELECT any_value(x1) AS r, count(*) AS c FROM input",
            answer: picked(&[Some("42"), Some("2")]),
            expected_verdict: "passed",
        },
        PickTestCase {
            description: "a wrong value beside a valid pick fails",
            query: "SELECT any_value(x1) AS r, count(*) AS c FROM input",
            answer: picked(&[Some("42"), Some("3")]),
            expected_verdict: "failed",
        },
    ];
    for test_case in test_cases {
        let (verdict, _, _) = reverse_verdict(
            (test_case.query, None),
            (&ROW_CHOICE, Some(test_case.answer.clone())),
            &ROW_CHOICE,
        );
        assert_eq!(
            tag(&verdict.verdict),
            test_case.expected_verdict,
            "{}: {:?}",
            test_case.description,
            verdict.verdict
        );
    }
}

#[test]
fn given_a_conversion_with_no_setup_when_keyed_then_its_key_is_the_one_its_query_alone_had() {
    let test_cases = [ScriptTestCase {
        description: "no definitions",
        query: CONVERTED,
        expected_script: CONVERTED,
    }];
    for test_case in test_cases {
        let key = bigquery_evidence()
            .result_key("form.toml#t001", &recorded_script(&[], test_case.query));
        assert_eq!(
            key,
            crate::results::main::content_sha256::content_sha256(
                format!(
                    "sqlbabel-reverse/1\nform.toml#t001\n{}",
                    test_case.expected_script
                )
                .as_bytes()
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_gamma_rounding_when_verified_then_only_its_column_has_the_sixteen_ulp_bound() {
    const GAMMA: FixedConversion = FixedConversion {
        divergences: &["gamma_rounding"],
        ..PLAIN
    };
    let query = "SELECT 1.0::DOUBLE AS r, 1.0::DOUBLE AS c FROM input WHERE x1 IS NOT NULL";
    let test_cases = [
        RoundingTestCase {
            description: "at the limit",
            converter: &GAMMA,
            first: 16,
            second: 0,
            expected_verdict: "passed",
            expected_limit: Some(16),
        },
        RoundingTestCase {
            description: "above the limit",
            converter: &GAMMA,
            first: 17,
            second: 0,
            expected_verdict: "failed",
            expected_limit: None,
        },
        RoundingTestCase {
            description: "neighbor stays exact",
            converter: &GAMMA,
            first: 0,
            second: 1,
            expected_verdict: "failed",
            expected_limit: None,
        },
        RoundingTestCase {
            description: "unrelated call stays exact",
            converter: &PLAIN,
            first: 1,
            second: 0,
            expected_verdict: "failed",
            expected_limit: None,
        },
    ];
    for test_case in test_cases {
        let converter = test_case.converter;
        let shifted = |n: u64| f64::from_bits(1_f64.to_bits() + n).to_string();
        let answer = serde_json::json!({
            "state": "SUCCEEDED",
            "columns": [{"name":"r", "type":"FLOAT64"}, {"name":"c", "type":"FLOAT64"}],
            "rows": [[shifted(test_case.first), shifted(test_case.second)]], "row_count": 1,
        });
        let (result, _, _) = reverse_verdict((query, None), (converter, Some(answer)), converter);
        assert_eq!(
            tag(&result.verdict),
            test_case.expected_verdict,
            "{}: {:?}",
            test_case.description,
            result.verdict
        );
        assert_eq!(
            result.float64_ulps, test_case.expected_limit,
            "{}",
            test_case.description
        );
    }
}
