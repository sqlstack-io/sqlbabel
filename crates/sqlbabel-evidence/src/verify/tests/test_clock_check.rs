//! A clock case's date and time columns between each engine's readings, rounded outwards to their precision.

use std::path::Path;
use std::sync::Arc;

use arrow::array::{
    ArrayRef, Date32Array, Int64Array, Time64MicrosecondArray, TimestampMicrosecondArray,
};
use arrow::datatypes::{DataType, Field, Schema, TimeUnit};
use arrow::record_batch::RecordBatch;
use sqlbabel_compare::comparison::models::{RecordedColumn, RecordedResult, RowOrder};
use sqlbabel_compare::values::models::ResultSet;
use sqlbabel_policy::policy::main::load_policy::load_policy;
use sqlbabel_policy::policy::models::Policy;

use crate::results::models::ClockReadings;
use crate::verify::_helpers::clock_check::clock_problem;

/// 2026-11-30 12:00:00 UTC in microseconds since 1970.
const NOON: i64 = 1_796_040_000_000_000;
/// Microseconds in a day.
const DAY: i64 = 86_400_000_000;

/// One column of a clock case's result on both sides, the readings, and whether it is shown.
struct ClockTestCase {
    description: &'static str,
    /// The PostgreSQL type, the Arrow type, and the column's precision.
    column: (&'static str, DataType, Option<u8>),
    /// The recorded value and the recording's readings.
    recorded: (Option<i64>, (i64, i64)),
    /// The replayed value and the replay's readings.
    replayed: (Option<i64>, (i64, i64)),
    /// A fragment of the problem, or `None` when the result is shown.
    expected_problem: Option<&'static str>,
}

/// The repository's PostgreSQL policy, whose type equalities the check reads.
fn postgres_policy() -> Policy {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-postgres.toml");
    load_policy(&path).expect("the PostgreSQL policy is valid")
}

/// One column `r` of `data_type` holding `value`, then an `INT8` column `n` holding `count`.
fn rows(data_type: &DataType, value: Option<i64>, count: i64) -> ResultSet {
    let array: ArrayRef = match data_type {
        DataType::Timestamp(_, zone) => {
            Arc::new(TimestampMicrosecondArray::from(vec![value]).with_timezone_opt(zone.clone()))
        }
        DataType::Date32 => Arc::new(Date32Array::from(vec![value.map(|days| days as i32)])),
        _ => Arc::new(Time64MicrosecondArray::from(vec![value])),
    };
    let schema = Arc::new(Schema::new(vec![
        Field::new("r", data_type.clone(), true),
        Field::new("n", DataType::Int64, true),
    ]));
    let counts: ArrayRef = Arc::new(Int64Array::from(vec![count]));
    let batch = RecordBatch::try_new(Arc::clone(&schema), vec![array, counts]).expect("batch");
    ResultSet {
        schema,
        batches: vec![batch],
    }
}

fn check(
    test_case: &ClockTestCase,
    (readings, replayed_count, zone): (Option<ClockReadings>, i64, &str),
) -> Option<String> {
    let policy = postgres_policy();
    let (type_name, data_type, precision) = &test_case.column;
    let recorded = RecordedResult {
        columns: vec![
            RecordedColumn {
                name: "r".to_owned(),
                snowflake_type: (*type_name).to_owned(),
                sub_microsecond_checked: false,
            },
            RecordedColumn {
                name: "n".to_owned(),
                snowflake_type: "INT8".to_owned(),
                sub_microsecond_checked: false,
            },
        ],
        rows: rows(data_type, test_case.recorded.0, 1),
    };
    let readings = readings.map(|readings| ClockReadings {
        precisions: vec![*precision, None],
        ..readings
    });
    let replayed = rows(data_type, test_case.replayed.0, replayed_count);
    let (before, after) = test_case.replayed.1;
    clock_problem(
        (&recorded, readings.as_ref()),
        (&replayed, before, after),
        (zone, RowOrder::Ordered, &policy.comparator),
    )
}

fn readings((before_micros, after_micros): (i64, i64)) -> ClockReadings {
    ClockReadings {
        before_micros,
        after_micros,
        precisions: Vec::new(),
    }
}

#[test]
fn given_clock_values_when_checked_then_only_values_between_their_engines_readings_pass() {
    let zoned = DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into()));
    let naive = DataType::Timestamp(TimeUnit::Microsecond, None);
    let time = DataType::Time64(TimeUnit::Microsecond);
    let test_cases = [
        ClockTestCase {
            description: "a timestamp with time zone between each engine's own readings",
            column: ("TIMESTAMPTZ", zoned.clone(), Some(6)),
            recorded: (Some(NOON + 5), (NOON, NOON + 10)),
            replayed: (Some(NOON + 1_000_000), (NOON + 999_000, NOON + 1_001_000)),
            expected_problem: None,
        },
        ClockTestCase {
            description: "a value at each reading itself is between them",
            column: ("TIMESTAMPTZ", zoned.clone(), Some(6)),
            recorded: (Some(NOON), (NOON, NOON + 10)),
            replayed: (Some(NOON + 10), (NOON, NOON + 10)),
            expected_problem: None,
        },
        ClockTestCase {
            description: "a recorded value one microsecond before the reading before the query",
            column: ("TIMESTAMPTZ", zoned.clone(), Some(6)),
            recorded: (Some(NOON - 1), (NOON, NOON + 10)),
            replayed: (Some(NOON + 5), (NOON, NOON + 10)),
            expected_problem: Some("the recording's column 0: the value"),
        },
        ClockTestCase {
            description: "a replayed value one microsecond after the reading after the query",
            column: ("TIMESTAMPTZ", zoned.clone(), Some(6)),
            recorded: (Some(NOON + 5), (NOON, NOON + 10)),
            replayed: (Some(NOON + 11), (NOON, NOON + 10)),
            expected_problem: Some("the replay's column 0: the value"),
        },
        ClockTestCase {
            description: "a replayed value between the recording's readings but not the replay's own",
            column: ("TIMESTAMPTZ", zoned.clone(), Some(6)),
            recorded: (Some(NOON + 5), (NOON, NOON + 10)),
            replayed: (Some(NOON + 5), (NOON + 20, NOON + 30)),
            expected_problem: Some("the replay's column 0"),
        },
        ClockTestCase {
            description: "a timestamp(0) rounded up past the reading after, to the next whole second",
            column: ("TIMESTAMP", naive.clone(), Some(0)),
            recorded: (Some(NOON + 1_000_000), (NOON + 400_000, NOON + 600_000)),
            replayed: (Some(NOON), (NOON + 400_000, NOON + 600_000)),
            expected_problem: None,
        },
        ClockTestCase {
            description: "a timestamp(0) one second past the readings' rounded bound",
            column: ("TIMESTAMP", naive.clone(), Some(0)),
            recorded: (Some(NOON + 2_000_000), (NOON + 400_000, NOON + 600_000)),
            replayed: (Some(NOON), (NOON + 400_000, NOON + 600_000)),
            expected_problem: Some("the recording's column 0"),
        },
        ClockTestCase {
            description: "a timestamp(0) one second before the readings' rounded bound",
            column: ("TIMESTAMP", naive.clone(), Some(0)),
            recorded: (Some(NOON), (NOON + 400_000, NOON + 600_000)),
            replayed: (Some(NOON - 1_000_000), (NOON + 400_000, NOON + 600_000)),
            expected_problem: Some("the replay's column 0"),
        },
        ClockTestCase {
            description: "a date, the readings on one day",
            column: ("DATE", DataType::Date32, None),
            recorded: (Some(NOON / DAY), (NOON, NOON + 10)),
            replayed: (Some(NOON / DAY), (NOON, NOON + 10)),
            expected_problem: None,
        },
        ClockTestCase {
            description: "a date the day after the readings",
            column: ("DATE", DataType::Date32, None),
            recorded: (Some(NOON / DAY + 1), (NOON, NOON + 10)),
            replayed: (Some(NOON / DAY), (NOON, NOON + 10)),
            expected_problem: Some("the recording's column 0"),
        },
        ClockTestCase {
            description: "a date the day before the readings",
            column: ("DATE", DataType::Date32, None),
            recorded: (Some(NOON / DAY), (NOON, NOON + 10)),
            replayed: (Some(NOON / DAY - 1), (NOON, NOON + 10)),
            expected_problem: Some("the replay's column 0"),
        },
        ClockTestCase {
            description: "a time of day between the readings",
            column: ("TIME", time.clone(), Some(6)),
            recorded: (Some(NOON % DAY + 5), (NOON, NOON + 10)),
            replayed: (Some(NOON % DAY + 10), (NOON, NOON + 10)),
            expected_problem: None,
        },
        ClockTestCase {
            description: "a time of day one microsecond past the reading after",
            column: ("TIME", time.clone(), Some(6)),
            recorded: (Some(NOON % DAY + 11), (NOON, NOON + 10)),
            replayed: (Some(NOON % DAY + 5), (NOON, NOON + 10)),
            expected_problem: Some("the recording's column 0"),
        },
        ClockTestCase {
            description: "readings that span midnight bound no time of day",
            column: ("TIME", time.clone(), Some(6)),
            recorded: (Some(5), (NOON + DAY / 2 - 10, NOON + DAY / 2 + 10)),
            replayed: (Some(5), (NOON + DAY / 2 - 10, NOON + DAY / 2 + 10)),
            expected_problem: Some("span midnight"),
        },
        ClockTestCase {
            description: "a NULL clock value",
            column: ("TIMESTAMPTZ", zoned.clone(), Some(6)),
            recorded: (None, (NOON, NOON + 10)),
            replayed: (None, (NOON, NOON + 10)),
            expected_problem: Some("a clock value is NULL"),
        },
        ClockTestCase {
            description: "a timestamp whose precision the recording does not know",
            column: ("TIMESTAMPTZ", zoned.clone(), None),
            recorded: (Some(NOON + 5), (NOON, NOON + 10)),
            replayed: (Some(NOON + 5), (NOON, NOON + 10)),
            expected_problem: Some("no known precision"),
        },
        ClockTestCase {
            description: "a recorded type no type equality admits beside the replayed one",
            column: ("TIMESTAMP", zoned, Some(6)),
            recorded: (Some(NOON + 5), (NOON, NOON + 10)),
            replayed: (Some(NOON + 5), (NOON, NOON + 10)),
            expected_problem: Some("no declared type equality"),
        },
    ];
    for test_case in &test_cases {
        let problem = check(test_case, (Some(readings(test_case.recorded.1)), 1, "UTC"));
        match (test_case.expected_problem, &problem) {
            (None, None) => {}
            (Some(fragment), Some(problem)) if problem.contains(fragment) => {}
            (expected, actual) => panic!(
                "{}: expected {expected:?}, got {actual:?}",
                test_case.description
            ),
        }
    }
}

#[test]
fn given_a_clock_case_missing_what_its_bound_needs_when_checked_then_it_fails() {
    let test_case = ClockTestCase {
        description: "a timestamp between its readings",
        column: (
            "TIMESTAMPTZ",
            DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into())),
            Some(6),
        ),
        recorded: (Some(NOON + 5), (NOON, NOON + 10)),
        replayed: (Some(NOON + 5), (NOON, NOON + 10)),
        expected_problem: None,
    };
    let shown = check(&test_case, (Some(readings(test_case.recorded.1)), 1, "UTC"));
    assert_eq!(shown, None, "{}", test_case.description);
    let cases: [(&str, Option<String>, &str); 3] = [
        (
            "a recording without readings",
            check(&test_case, (None, 1, "UTC")),
            "no clock readings",
        ),
        (
            "a session zone other than UTC",
            check(
                &test_case,
                (Some(readings(test_case.recorded.1)), 1, "Europe/Paris"),
            ),
            "no clock bound reads the session zone",
        ),
        (
            "another column that differs",
            check(&test_case, (Some(readings(test_case.recorded.1)), 2, "UTC")),
            "",
        ),
    ];
    for (description, problem, fragment) in cases {
        assert!(
            problem
                .as_deref()
                .is_some_and(|problem| problem.contains(fragment)),
            "{description}: got {problem:?}"
        );
    }
}
