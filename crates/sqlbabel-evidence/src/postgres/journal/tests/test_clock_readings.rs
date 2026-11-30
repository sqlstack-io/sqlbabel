//! A clock case's readings and column precisions, read from its journal line.

use crate::postgres::journal::_helpers::outcomes::{clock_precision, clock_readings};
use crate::postgres::journal::tests::helpers::{
    clock_journal_readings, clock_journal_row, clock_pending_case, journal_column,
};
use crate::postgres::journal::tests::test_types::{ClockPrecisionTestCase, ClockReadingsTestCase};

#[test]
fn given_column_type_texts_when_read_then_only_times_and_timestamps_have_a_precision() {
    let test_cases = [
        ClockPrecisionTestCase {
            description: "a zoned timestamp of three digits",
            type_text: "timestamp(3) with time zone",
            expected_precision: Some(3),
        },
        ClockPrecisionTestCase {
            description: "a naive timestamp of no digits",
            type_text: "timestamp(0) without time zone",
            expected_precision: Some(0),
        },
        ClockPrecisionTestCase {
            description: "a timestamp declaring no precision keeps microseconds",
            type_text: "timestamp with time zone",
            expected_precision: Some(6),
        },
        ClockPrecisionTestCase {
            description: "a zoned time declaring no precision keeps microseconds",
            type_text: "time with time zone",
            expected_precision: Some(6),
        },
        ClockPrecisionTestCase {
            description: "a time of two digits",
            type_text: "time(2) without time zone",
            expected_precision: Some(2),
        },
        ClockPrecisionTestCase {
            description: "a precision finer than microseconds is unknown",
            type_text: "timestamp(7) with time zone",
            expected_precision: None,
        },
        ClockPrecisionTestCase {
            description: "a precision of two digits is unknown",
            type_text: "timestamp(10) with time zone",
            expected_precision: None,
        },
        ClockPrecisionTestCase {
            description: "a date has no fractional seconds",
            type_text: "date",
            expected_precision: None,
        },
        ClockPrecisionTestCase {
            description: "an integer reads no clock",
            type_text: "integer",
            expected_precision: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            clock_precision(&journal_column(test_case.type_text)),
            test_case.expected_precision,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_clock_bounds_and_readings_when_read_then_only_a_clock_case_with_ordered_readings_has_them()
{
    let test_cases = [
        ClockReadingsTestCase {
            description: "a clock case with ordered readings",
            clock: true,
            readings: Some((10, 20)),
            expected_readings: Ok(Some(clock_journal_readings(10, 20))),
        },
        ClockReadingsTestCase {
            description: "readings taken at the same microsecond",
            clock: true,
            readings: Some((10, 10)),
            expected_readings: Ok(Some(clock_journal_readings(10, 10))),
        },
        ClockReadingsTestCase {
            description: "a reading after the query earlier than the one before it",
            clock: true,
            readings: Some((20, 10)),
            expected_readings: Err("the clock reading after the query is before the one before it"),
        },
        ClockReadingsTestCase {
            description: "a clock case without readings",
            clock: true,
            readings: None,
            expected_readings: Err("the clock case has no clock readings"),
        },
        ClockReadingsTestCase {
            description: "readings answering a case without a clock bound",
            clock: false,
            readings: Some((10, 20)),
            expected_readings: Err("a case without a clock bound has clock readings"),
        },
        ClockReadingsTestCase {
            description: "a case without a clock bound or readings",
            clock: false,
            readings: None,
            expected_readings: Ok(None),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            clock_readings(
                &clock_pending_case(test_case.clock),
                &clock_journal_row(test_case.readings)
            ),
            test_case.expected_readings.map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}
