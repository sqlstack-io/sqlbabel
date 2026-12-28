//! Calendar steps over dates and text.

use crate::blocks::constants::{CAST, DATE_ADD, DATE_ADD_AMOUNT, DATE_DIFF, DATE_PART, DATE_TRUNC};
use crate::blocks::constants::{EPOCH_TO_TIMESTAMP, FORMATTED_TEXT_TO_DATE};
use crate::blocks::main::cast::cast;
use crate::blocks::models::TextFailure;
use crate::macros::constants::TIME_ZONE_V1;
use crate::temporal::constants::{DATE_FORMATS, YMD_MASK};
use crate::temporal::constants::{DATE_FROM_PARTS, WEEKDAY_SHIFT};
use crate::temporal::main::date_add_amount::date_add_amount;
use crate::temporal::main::date_add_value::date_add_value;
use crate::temporal::main::date_diff_value::date_diff_value;
use crate::temporal::main::date_from_parts::date_from_parts;
use crate::temporal::main::date_part_value::date_part_value;
use crate::temporal::main::date_trunc_value::date_trunc_value;
use crate::temporal::main::epoch_to_timestamp::epoch_to_timestamp;
use crate::temporal::main::formatted_text_to_date::formatted_text_to_date;
use crate::times::constants::{TEXT_TO_TIME, TIME_DIFF, WRITTEN_CLOCK_TEXT};
use crate::times::main::text_to_time::text_to_time;
use crate::times::main::time_diff_value::time_diff_value;
use crate::times::main::written_clock_text::written_clock_text;
use crate::times::models::TimeFormat;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::constants::{
    TIME_DIFF_MICROSECONDS_TYPE, TIME_DIFF_TYPE,
};
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::raises::main::raised::raised;
use crate::steps::constants::DECIMAL38_FAMILY;
use crate::steps::models::{Discharge, Guard, Operand, OperandType, Property, Step, StepTypes};
use crate::weekdays::main::weekday_shift::weekday_shift;

const SPELLING: Guard = Guard {
    name: "unrecorded spelling",
    raises: "date_text_spelling#?: unrecorded date spelling",
    discharge: Discharge::Never,
};

/// A numeric year, month and day with the reader's recorded widths and separators.
pub(crate) const DATE_YMD: Step = Step {
    id: "snowflake.date_ymd",
    meaning: "TO_DATE(text, 'YYYY-MM-DD') with one to four year digits and one or two month and day digits",
    operands: &[Operand {
        name: "text",
        ty: OperandType::Scalar("text"),
    }],
    block: FORMATTED_TEXT_TO_DATE,
    guards: &[
        SPELLING,
        Guard {
            name: "invalid date",
            raises: "sqlbabel:100097#?: Can't parse the text as date with the format",
            discharge: Discharge::Never,
        },
    ],
    lowering: |args, _, log| ymd(args, false, log),
    ..TRUNC_YEAR
};
/// TRY_ nulls impossible dates and known rejected spellings, never unknown spellings.
pub(crate) const TRY_DATE_YMD: Step = Step {
    id: "snowflake.try_date_ymd",
    meaning: "TRY_TO_DATE(text, 'YYYY-MM-DD') returning NULL for impossible dates and recorded rejections",
    block: FORMATTED_TEXT_TO_DATE,
    guards: &[SPELLING],
    lowering: |args, _, log| ymd(args, true, log),
    ..DATE_YMD
};

const CLOCK_SPELLING: Guard = Guard {
    name: "unrecorded spelling",
    raises: "date_text_spelling#?: text spelled as no recording shows Snowflake reading or rejecting as a time",
    discharge: Discharge::Never,
};
/// Read HH24:MI with an error on recorded rejections.
pub(crate) const TIME_HM: Step = Step {
    id: "snowflake.time_hm",
    meaning: "TO_TIME(text, 'HH24:MI') in recorded clock spellings",
    lowering: |args, _, log| clock_text(args, TimeFormat::HourMinute, TextFailure::Text, log),
    block: TEXT_TO_TIME,
    result: |_| Ok(SnowflakeType::Time { precision: 9 }),
    guards: &[
        CLOCK_SPELLING,
        Guard {
            name: "invalid clock",
            raises: "sqlbabel:100136#?: Can't parse as time with the format",
            discharge: Discharge::Never,
        },
    ],
    ..DATE_YMD
};
/// Read HH24:MI with NULL on recorded rejections.
pub(crate) const TRY_TIME_HM: Step = Step {
    id: "snowflake.try_time_hm",
    meaning: "TRY_TO_TIME(text, 'HH24:MI') in recorded clock spellings",
    lowering: |args, _, log| clock_text(args, TimeFormat::HourMinute, TextFailure::Null, log),
    guards: &[CLOCK_SPELLING],
    block: TEXT_TO_TIME,
    ..TIME_HM
};
/// Read HH24MI with an error on recorded rejections.
pub(crate) const TIME_COMPACT: Step = Step {
    id: "snowflake.time_compact",
    meaning: "TO_TIME(text, 'HH24MI') in recorded clock spellings",
    lowering: |args, _, log| {
        clock_text(args, TimeFormat::CompactHourMinute, TextFailure::Text, log)
    },
    block: TEXT_TO_TIME,
    ..TIME_HM
};
/// Read HH24MI with NULL on recorded rejections.
pub(crate) const TRY_TIME_COMPACT: Step = Step {
    id: "snowflake.try_time_compact",
    meaning: "TRY_TO_TIME(text, 'HH24MI') in recorded clock spellings",
    lowering: |args, _, log| {
        clock_text(args, TimeFormat::CompactHourMinute, TextFailure::Null, log)
    },
    block: TEXT_TO_TIME,
    ..TRY_TIME_HM
};
/// Read HH12:MI AM with an error on recorded rejections.
pub(crate) const TIME_PERIOD: Step = Step {
    id: "snowflake.time_period",
    meaning: "TO_TIME(text, 'HH12:MI AM') in recorded clock spellings",
    lowering: |args, _, log| clock_text(args, TimeFormat::HourMinutePeriod, TextFailure::Text, log),
    block: TEXT_TO_TIME,
    ..TIME_HM
};
/// Read HH12:MI AM with NULL on recorded rejections.
pub(crate) const TRY_TIME_PERIOD: Step = Step {
    id: "snowflake.try_time_period",
    meaning: "TRY_TO_TIME(text, 'HH12:MI AM') in recorded clock spellings",
    lowering: |args, _, log| clock_text(args, TimeFormat::HourMinutePeriod, TextFailure::Null, log),
    block: TEXT_TO_TIME,
    ..TRY_TIME_HM
};
const INVALID_DAY: &str = "sqlbabel:100059#?: Weekday is not recognized";

/// An integral count of seconds since midnight on 1970-01-01.
pub(crate) const EPOCH_SECONDS: Step = Step {
    id: "snowflake.epoch_seconds",
    meaning: "TO_TIMESTAMP_NTZ(integer, 0): seconds since 1970-01-01, within years 1 to 9999",
    lowering: |args, _, log| epoch(args, 0, log),
    result: |_| Ok(SnowflakeType::TimestampNtz { precision: 0 }),
    operands: &[Operand {
        name: "units",
        ty: OperandType::Scalar(DECIMAL38_FAMILY),
    }],
    block: EPOCH_TO_TIMESTAMP,
    guards: &[Guard {
        name: "epoch outside years 1 to 9999",
        raises: "timestamp_range#?: an epoch count outside the years 1 to 9999 or DuckDB's range",
        discharge: Discharge::Never,
    }],
    ..DATE_YEAR
};
/// An integral count of milliseconds since midnight on 1970-01-01.
pub(crate) const EPOCH_MILLISECONDS: Step = Step {
    id: "snowflake.epoch_milliseconds",
    meaning: "TO_TIMESTAMP_NTZ(integer, 3): milliseconds since 1970-01-01, within years 1 to 9999",
    lowering: |args, _, log| epoch(args, 3, log),
    result: |_| Ok(SnowflakeType::TimestampNtz { precision: 3 }),
    block: EPOCH_TO_TIMESTAMP,
    ..EPOCH_SECONDS
};
/// An integral count of microseconds since midnight on 1970-01-01.
pub(crate) const EPOCH_MICROSECONDS: Step = Step {
    id: "snowflake.epoch_microseconds",
    meaning: "TO_TIMESTAMP_NTZ(integer, 6): microseconds since 1970-01-01, within years 1 to 9999",
    lowering: |args, _, log| epoch(args, 6, log),
    result: |_| Ok(SnowflakeType::TimestampNtz { precision: 6 }),
    block: EPOCH_TO_TIMESTAMP,
    ..EPOCH_SECONDS
};
/// Keep the exact zone spelling, including case, before any time zone arithmetic.
pub(crate) const RECORDED_ZONE: Step = Step {
    id: "snowflake.recorded_zone",
    meaning: "CONVERT_TIMEZONE zone name from a column, checked against recorded spellings",
    block: TIME_ZONE_V1,
    operands: &[Operand {
        name: "zone",
        ty: OperandType::Scalar("text"),
    }],
    types: StepTypes::Fixed,
    lowering: |args, _, log| {
        let [zone] = args else {
            return Err("expected one zone name".to_owned());
        };
        log.building_block(TIME_ZONE_V1);
        Ok(crate::zones::main::recorded_zone::recorded_zone(zone))
    },
    result: |_| Ok(SnowflakeType::Varchar),
    guards: &[Guard {
        name: "unrecorded zone",
        raises: "time_zone_spelling#?: a time zone name whose spelling no recording shows Snowflake accepting",
        discharge: Discharge::Never,
    }],
    properties: &[Property::NullPropagating, Property::Deterministic],
};

/// Preserve all nine wall-clock digits of a validated, explicitly offset timestamp.
pub(crate) const OFFSET_TEXT: Step = Step {
    id: "snowflake.offset_text",
    meaning: "TO_CHAR with FF9 TZH:TZM on validated YYYY-MM-DD HH:MM:SS[.fraction] ±HH[:]MM text in TIMESTAMP_NS range, writing either zero offset as Z",
    operands: &[Operand {
        name: "stamp",
        ty: OperandType::Scalar("text"),
    }],
    block: WRITTEN_CLOCK_TEXT,
    types: StepTypes::Fixed,
    lowering: |args, _, log| {
        log.building_block(WRITTEN_CLOCK_TEXT);
        let [text] = args else {
            return Err("expected one offset timestamp".to_owned());
        };
        let wall = format!("CAST(regexp_replace({text}, ' [+-][0-9:]+$', '') AS TIMESTAMP_NS)");
        Ok(written_clock_text(&wall, text, true))
    },
    result: |_| Ok(SnowflakeType::Varchar),
    guards: &[],
    properties: &[Property::NullPropagating, Property::Deterministic],
};

/// Read the local date before converting the timestamp to an instant loses its offset.
pub(crate) const OFFSET_DATE: Step = Step {
    id: "snowflake.offset_date",
    meaning: "Local date of validated YYYY-MM-DD HH:MM:SS[.fraction] ±HH[:]MM text in TIMESTAMP_NS range",
    block: DATE_PART,
    lowering: |args, _, log| {
        log.building_block(DATE_PART);
        let [text] = args else {
            return Err("expected one offset timestamp".to_owned());
        };
        let failure = raised(OFFSET_DATE_RANGE);
        Ok(format!(
            "IF(left({text}, 4) = '0000', {failure}, CAST(left({text}, 10) AS DATE))"
        ))
    },
    result: |_| Ok(SnowflakeType::Date),
    guards: &[Guard {
        name: "offset date range",
        raises: OFFSET_DATE_RANGE,
        discharge: Discharge::Never,
    }],
    ..OFFSET_TEXT
};

const OFFSET_DATE_RANGE: &str =
    "timestamp_range#?: offset timestamp outside the supported date range";

/// The requested weekday strictly after the input date.
pub(crate) const NEXT_DAY: Step = Step {
    id: "snowflake.next_day",
    meaning: "NEXT_DAY(date, day): the first matching weekday strictly after date, using the first two letters after leading spaces",
    operands: &[
        Operand {
            name: "date",
            ty: OperandType::Scalar("date"),
        },
        Operand {
            name: "day",
            ty: OperandType::Scalar("text"),
        },
    ],
    block: WEEKDAY_SHIFT,
    types: StepTypes::Fixed,
    lowering: |args, _, log| shift(args, log, "+"),
    result: |_| Ok(SnowflakeType::Date),
    guards: &[Guard {
        name: "unrecognized weekday with a non-NULL date",
        raises: INVALID_DAY,
        discharge: Discharge::Never,
    }],
    properties: &[Property::NullPropagating, Property::Deterministic],
};

/// The requested weekday strictly before the input date.
pub(crate) const PREVIOUS_DAY: Step = Step {
    id: "snowflake.previous_day",
    meaning: "PREVIOUS_DAY(date, day): the last matching weekday strictly before date, using the first two letters after leading spaces",
    lowering: |args, _, log| shift(args, log, "-"),
    block: WEEKDAY_SHIFT,
    ..NEXT_DAY
};

/// The calendar year of a DATE.
pub(crate) const DATE_YEAR: Step = Step {
    id: "snowflake.date_year",
    meaning: "DATE_PART(YEAR, date): the calendar year",
    lowering: |args, _, log| calendar(args, "YEAR", 4, log),
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 4,
            scale: 0,
        })
    },
    operands: &[Operand {
        name: "date",
        ty: OperandType::Scalar("date"),
    }],
    block: DATE_PART,
    types: StepTypes::Fixed,
    guards: &[],
    properties: &[Property::NullPropagating, Property::Deterministic],
};

/// The quarter from 1 to 4 of a DATE.
pub(crate) const DATE_QUARTER: Step = Step {
    id: "snowflake.date_quarter",
    meaning: "DATE_PART(QUARTER, date): the quarter from 1 to 4",
    lowering: |args, _, log| calendar(args, "QUARTER", 2, log),
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 2,
            scale: 0,
        })
    },
    block: DATE_PART,
    ..DATE_YEAR
};

/// The month from 1 to 12 of a DATE.
pub(crate) const DATE_MONTH: Step = Step {
    id: "snowflake.date_month",
    meaning: "DATE_PART(MONTH, date): the month from 1 to 12",
    lowering: |args, _, log| calendar(args, "MONTH", 2, log),
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 2,
            scale: 0,
        })
    },
    block: DATE_PART,
    ..DATE_YEAR
};

/// The day of the month of a DATE.
pub(crate) const DATE_DAY: Step = Step {
    id: "snowflake.date_day",
    meaning: "DATE_PART(DAY, date): the day of the month",
    lowering: |args, _, log| calendar_integer(args, ("DAY", SnowflakeType::Date), log),
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 2,
            scale: 0,
        })
    },
    block: DATE_PART,
    ..DATE_YEAR
};

/// The ISO week of a DATE.
pub(crate) const DATE_WEEK: Step = Step {
    id: "snowflake.date_week",
    meaning: "DATE_PART(WEEK, date): the ISO week",
    lowering: |args, _, log| calendar_integer(args, ("WEEK", SnowflakeType::Date), log),
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 2,
            scale: 0,
        })
    },
    block: DATE_PART,
    ..DATE_YEAR
};

/// The ISO week year of a DATE.
pub(crate) const DATE_YEAROFWEEK: Step = Step {
    id: "snowflake.date_isoyear",
    meaning: "DATE_PART(YEAROFWEEK, date): the ISO week year",
    lowering: |args, _, log| calendar_integer(args, ("YEAROFWEEK", SnowflakeType::Date), log),
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 4,
            scale: 0,
        })
    },
    block: DATE_PART,
    ..DATE_YEAR
};

/// ISO week of a wall clock, after flooring nanoseconds to microseconds.
pub(crate) const TIMESTAMP_WEEK: Step = Step {
    id: "snowflake.timestamp_week",
    meaning: "ISO week of a local timestamp",
    operands: &[Operand {
        name: "date",
        ty: OperandType::Scalar("timestamp"),
    }],
    block: DATE_PART,
    ..DATE_WEEK
};
/// ISO week year of a local timestamp.
pub(crate) const TIMESTAMP_YEAROFWEEK: Step = Step {
    id: "snowflake.timestamp_isoyear",
    meaning: "ISO week year of a local timestamp",
    operands: TIMESTAMP_WEEK.operands,
    block: DATE_PART,
    ..DATE_YEAROFWEEK
};
/// ISO week with nanoseconds floored to the containing microsecond before extraction.
pub(crate) const NANOS_WEEK: Step = Step {
    id: "snowflake.nanos_week",
    meaning: "ISO week of a local nanosecond timestamp",
    operands: &[Operand {
        name: "date",
        ty: OperandType::Scalar("timestamp_ns"),
    }],
    lowering: |args, _, log| {
        calendar_integer(
            args,
            ("WEEK", SnowflakeType::TimestampNtz { precision: 9 }),
            log,
        )
    },
    block: DATE_PART,
    ..DATE_WEEK
};
/// ISO year with nanoseconds floored to the containing microsecond before extraction.
pub(crate) const NANOS_YEAROFWEEK: Step = Step {
    id: "snowflake.nanos_isoyear",
    meaning: "ISO week year of a local nanosecond timestamp",
    operands: NANOS_WEEK.operands,
    lowering: |args, _, log| {
        calendar_integer(
            args,
            ("YEAROFWEEK", SnowflakeType::TimestampNtz { precision: 9 }),
            log,
        )
    },
    block: DATE_PART,
    ..DATE_YEAROFWEEK
};
/// The ISO week integer, from 1 to 53, as NUMBER(2,0).
pub(crate) const WEEK_NUMBER: Step = Step {
    id: "snowflake.week_number",
    meaning: "Cast an ISO week in 1..53 to NUMBER(2,0)",
    lowering: |args, _, log| part_number(args, 2, log),
    operands: &[Operand {
        name: "part",
        ty: OperandType::Scalar("bigint"),
    }],
    block: CAST,
    ..DATE_WEEK
};
/// The ISO year integer of a supported date, as NUMBER(4,0).
pub(crate) const WEEK_YEAR_NUMBER: Step = Step {
    id: "snowflake.week_year_number",
    meaning: "Cast an ISO week year in 1..9999 to NUMBER(4,0)",
    lowering: |args, _, log| part_number(args, 4, log),
    operands: WEEK_NUMBER.operands,
    block: CAST,
    ..DATE_YEAROFWEEK
};

/// The weekday from Sunday 0 to Saturday 6 of a DATE.
pub(crate) const DATE_DAYOFWEEK: Step = Step {
    id: "snowflake.date_dow",
    meaning: "DATE_PART(DAYOFWEEK, date): the weekday from Sunday 0 to Saturday 6",
    lowering: |args, _, log| calendar_integer(args, ("DAYOFWEEK", SnowflakeType::Date), log),
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 2,
            scale: 0,
        })
    },
    block: DATE_PART,
    ..DATE_YEAR
};

/// The weekday from Monday 1 to Sunday 7 of a DATE.
pub(crate) const DATE_DAYOFWEEKISO: Step = Step {
    id: "snowflake.date_isodow",
    meaning: "DATE_PART(DAYOFWEEKISO, date): the weekday from Monday 1 to Sunday 7",
    lowering: |args, _, log| calendar(args, "DAYOFWEEKISO", 2, log),
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 2,
            scale: 0,
        })
    },
    block: DATE_PART,
    ..DATE_YEAR
};

/// The day of the year starting at 1 of a DATE.
pub(crate) const DATE_DAYOFYEAR: Step = Step {
    id: "snowflake.date_doy",
    meaning: "DATE_PART(DAYOFYEAR, date): the day of the year starting at 1",
    lowering: |args, _, log| calendar_integer(args, ("DAYOFYEAR", SnowflakeType::Date), log),
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 4,
            scale: 0,
        })
    },
    block: DATE_PART,
    ..DATE_YEAR
};

/// The day of month of a local timestamp at precision 6.
pub(crate) const TIMESTAMP_DAY: Step = Step {
    id: "snowflake.timestamp_day",
    meaning: "The day of month of a local timestamp at precision 6",
    operands: TIMESTAMP_WEEK.operands,
    lowering: |args, _, log| {
        calendar_integer(
            args,
            ("DAY", SnowflakeType::TimestampNtz { precision: 6 }),
            log,
        )
    },
    block: DATE_PART,
    ..DATE_DAY
};
/// The day of month of a local timestamp at precision 9.
pub(crate) const NANOS_DAY: Step = Step {
    id: "snowflake.nanos_day",
    meaning: "The day of month of a local timestamp at precision 9",
    operands: NANOS_WEEK.operands,
    lowering: |args, _, log| {
        calendar_integer(
            args,
            ("DAY", SnowflakeType::TimestampNtz { precision: 9 }),
            log,
        )
    },
    block: DATE_PART,
    ..DATE_DAY
};
/// The weekday from Sunday zero of a local timestamp at precision 6.
pub(crate) const TIMESTAMP_DAYOFWEEK: Step = Step {
    id: "snowflake.timestamp_dow",
    meaning: "The weekday from Sunday zero of a local timestamp at precision 6",
    operands: TIMESTAMP_WEEK.operands,
    lowering: |args, _, log| {
        calendar_integer(
            args,
            ("DAYOFWEEK", SnowflakeType::TimestampNtz { precision: 6 }),
            log,
        )
    },
    block: DATE_PART,
    ..DATE_DAYOFWEEK
};
/// The weekday from Sunday zero of a local timestamp at precision 9.
pub(crate) const NANOS_DAYOFWEEK: Step = Step {
    id: "snowflake.nanos_dow",
    meaning: "The weekday from Sunday zero of a local timestamp at precision 9",
    operands: NANOS_WEEK.operands,
    lowering: |args, _, log| {
        calendar_integer(
            args,
            ("DAYOFWEEK", SnowflakeType::TimestampNtz { precision: 9 }),
            log,
        )
    },
    block: DATE_PART,
    ..DATE_DAYOFWEEK
};
/// The day of year of a local timestamp at precision 6.
pub(crate) const TIMESTAMP_DAYOFYEAR: Step = Step {
    id: "snowflake.timestamp_doy",
    meaning: "The day of year of a local timestamp at precision 6",
    operands: TIMESTAMP_WEEK.operands,
    lowering: |args, _, log| {
        calendar_integer(
            args,
            ("DAYOFYEAR", SnowflakeType::TimestampNtz { precision: 6 }),
            log,
        )
    },
    block: DATE_PART,
    ..DATE_DAYOFYEAR
};
/// The day of year of a local timestamp at precision 9.
pub(crate) const NANOS_DAYOFYEAR: Step = Step {
    id: "snowflake.nanos_doy",
    meaning: "The day of year of a local timestamp at precision 9",
    operands: NANOS_WEEK.operands,
    lowering: |args, _, log| {
        calendar_integer(
            args,
            ("DAYOFYEAR", SnowflakeType::TimestampNtz { precision: 9 }),
            log,
        )
    },
    block: DATE_PART,
    ..DATE_DAYOFYEAR
};
/// A day of month or Sunday-based weekday as NUMBER(2,0).
pub(crate) const DAY_NUMBER: Step = Step {
    id: "snowflake.day_number",
    meaning: "Cast a day of month or weekday in 0..31 to NUMBER(2,0)",
    block: CAST,
    ..WEEK_NUMBER
};
/// A day of year as NUMBER(4,0).
pub(crate) const YEAR_DAY_NUMBER: Step = Step {
    id: "snowflake.year_day_number",
    meaning: "Cast a day of year in 1..366 to NUMBER(4,0)",
    block: CAST,
    ..WEEK_YEAR_NUMBER
};

const DIFFERENCE_TYPE: SnowflakeType = SnowflakeType::Number {
    precision: 9,
    scale: 0,
};
/// The start of the year containing a DATE.
pub(crate) const TRUNC_YEAR: Step = Step {
    id: "snowflake.trunc_year",
    meaning: "DATE_TRUNC(YEAR, date): the first day of the year",
    lowering: |args, _, log| truncated(args, "YEAR", log),
    block: DATE_TRUNC,
    result: |_| Ok(SnowflakeType::Date),
    ..DATE_YEAR
};
/// Signed year boundaries between DATEs.
pub(crate) const DIFF_YEAR: Step = Step {
    id: "snowflake.diff_year",
    meaning: "DATEDIFF(YEAR, start, end): signed year boundaries crossed",
    lowering: |args, _, log| difference(args, "YEAR", log),
    block: DATE_DIFF,
    operands: &[
        Operand {
            name: "start",
            ty: OperandType::Scalar("date"),
        },
        Operand {
            name: "end",
            ty: OperandType::Scalar("date"),
        },
    ],
    result: |_| Ok(DIFFERENCE_TYPE),
    ..DATE_YEAR
};
/// The start of the quarter containing a DATE.
pub(crate) const TRUNC_QUARTER: Step = Step {
    id: "snowflake.trunc_quarter",
    meaning: "DATE_TRUNC(QUARTER, date): the first day of the quarter",
    lowering: |args, _, log| truncated(args, "QUARTER", log),
    block: DATE_TRUNC,
    ..TRUNC_YEAR
};
/// Signed quarter boundaries between DATEs.
pub(crate) const DIFF_QUARTER: Step = Step {
    id: "snowflake.diff_quarter",
    meaning: "DATEDIFF(QUARTER, start, end): signed quarter boundaries crossed",
    lowering: |args, _, log| difference(args, "QUARTER", log),
    block: DATE_DIFF,
    ..DIFF_YEAR
};
/// The start of the month containing a DATE.
pub(crate) const TRUNC_MONTH: Step = Step {
    id: "snowflake.trunc_month",
    meaning: "DATE_TRUNC(MONTH, date): the first day of the month",
    lowering: |args, _, log| truncated(args, "MONTH", log),
    block: DATE_TRUNC,
    ..TRUNC_YEAR
};
/// Signed month boundaries between DATEs.
pub(crate) const DIFF_MONTH: Step = Step {
    id: "snowflake.diff_month",
    meaning: "DATEDIFF(MONTH, start, end): signed month boundaries crossed",
    lowering: |args, _, log| difference(args, "MONTH", log),
    block: DATE_DIFF,
    ..DIFF_YEAR
};
/// The start of the week containing a DATE.
pub(crate) const TRUNC_WEEK: Step = Step {
    id: "snowflake.trunc_week",
    meaning: "DATE_TRUNC(WEEK, date): the first day of the week starting Monday",
    lowering: |args, _, log| truncated(args, "WEEK", log),
    block: DATE_TRUNC,
    ..TRUNC_YEAR
};
/// Signed week boundaries between DATEs.
pub(crate) const DIFF_WEEK: Step = Step {
    id: "snowflake.diff_week",
    meaning: "DATEDIFF(WEEK, start, end): signed week boundaries crossed (Monday starts a week)",
    lowering: |args, _, log| difference(args, "WEEK", log),
    block: DATE_DIFF,
    ..DIFF_YEAR
};
/// The start of the day containing a DATE.
pub(crate) const TRUNC_DAY: Step = Step {
    id: "snowflake.trunc_day",
    meaning: "DATE_TRUNC(DAY, date): the first day of the day",
    lowering: |args, _, log| truncated(args, "DAY", log),
    block: DATE_TRUNC,
    ..TRUNC_YEAR
};
/// Signed day boundaries between DATEs.
pub(crate) const DIFF_DAY: Step = Step {
    id: "snowflake.diff_day",
    meaning: "DATEDIFF(DAY, start, end): signed day boundaries crossed",
    lowering: |args, _, log| difference(args, "DAY", log),
    block: DATE_DIFF,
    ..DIFF_YEAR
};

/// Start on January 1, carry excess months, then carry excess days.
pub(crate) const FROM_PARTS: Step = Step {
    id: "snowflake.date_from_parts",
    meaning: "DATE_FROM_PARTS(year, month, day): normalize signed months and days in that order",
    operands: &[
        Operand {
            name: "year",
            ty: OperandType::Scalar("bigint"),
        },
        Operand {
            name: "month",
            ty: OperandType::Scalar("bigint"),
        },
        Operand {
            name: "day",
            ty: OperandType::Scalar("bigint"),
        },
    ],
    block: DATE_FROM_PARTS,
    lowering: |args, _, log| {
        let [year, month, day] = args else {
            return Err("DATE_FROM_PARTS takes three integers".to_owned());
        };
        Ok(date_from_parts((year, month, day), log))
    },
    ..TRUNC_YEAR
};

/// Snowflake rejects an amount outside the exact integer range before computing the interval.
pub(crate) const CHECK_AMOUNT: Step = Step {
    id: "snowflake.date_add_amount",
    meaning: "DATEADD amount: reject magnitudes greater than 2^53 before moving the date",
    operands: &[Operand {
        name: "amount",
        ty: OperandType::Scalar(DECIMAL38_FAMILY),
    }],
    block: DATE_ADD_AMOUNT,
    lowering: |args, _, log| {
        let [amount] = args else {
            return Err("an amount check takes one number".to_owned());
        };
        Ok(date_add_amount(amount, log))
    },
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 38,
            scale: 0,
        })
    },
    guards: &[Guard {
        name: "amount beyond 2^53",
        raises: "sqlbabel:100046#?: Numeric value out of range",
        discharge: Discharge::Never,
    }],
    ..DATE_YEAR
};
/// A DATE moved by whole years.
pub(crate) const ADD_YEAR: Step = Step {
    id: "snowflake.add_years",
    meaning: "DATEADD(YEAR, amount, date): move by whole years with month-end clamping",
    lowering: |args, _, log| added(args, "YEAR", log),
    block: DATE_ADD,
    operands: &[
        Operand {
            name: "date",
            ty: OperandType::Scalar("date"),
        },
        Operand {
            name: "amount",
            ty: OperandType::Scalar("bigint"),
        },
    ],
    guards: &[Guard {
        name: "interval outside the calendar limit",
        raises: "a DATEADD result beyond the range DuckDB holds, which no recording shows",
        discharge: Discharge::Never,
    }],
    properties: &[Property::Deterministic],
    ..TRUNC_YEAR
};
/// A DATE moved by whole quarters.
pub(crate) const ADD_QUARTER: Step = Step {
    id: "snowflake.add_quarters",
    meaning: "DATEADD(QUARTER, amount, date): move by whole quarters with month-end clamping",
    lowering: |args, _, log| added(args, "QUARTER", log),
    block: DATE_ADD,
    ..ADD_YEAR
};
/// A DATE moved by whole months.
pub(crate) const ADD_MONTH: Step = Step {
    id: "snowflake.add_months",
    meaning: "DATEADD(MONTH, amount, date): move by whole months with month-end clamping",
    lowering: |args, _, log| added(args, "MONTH", log),
    block: DATE_ADD,
    ..ADD_YEAR
};
/// A DATE moved by whole weeks.
pub(crate) const ADD_WEEK: Step = Step {
    id: "snowflake.add_weeks",
    meaning: "DATEADD(WEEK, amount, date): move by whole weeks",
    lowering: |args, _, log| added(args, "WEEK", log),
    block: DATE_ADD,
    ..ADD_YEAR
};
/// A DATE moved by whole days.
pub(crate) const ADD_DAY: Step = Step {
    id: "snowflake.add_days",
    meaning: "DATEADD(DAY, amount, date): move by whole days",
    lowering: |args, _, log| added(args, "DAY", log),
    block: DATE_ADD,
    ..ADD_YEAR
};

/// Signed hour boundaries between two clock readings.
pub(crate) const TIME_DIFF_HOUR: Step = Step {
    id: "snowflake.time_diff_hour",
    meaning: "DATEDIFF(HOUR, start, end): signed hour boundaries between TIMEs",
    lowering: |args, _, log| clock_difference(args, "HOUR", TIME_DIFF_TYPE, log),
    result: |_| Ok(TIME_DIFF_TYPE),
    operands: &[
        Operand {
            name: "start",
            ty: OperandType::Scalar("time"),
        },
        Operand {
            name: "end",
            ty: OperandType::Scalar("time"),
        },
    ],
    block: TIME_DIFF,
    ..DATE_YEAR
};
/// Signed minute boundaries between two clock readings.
pub(crate) const TIME_DIFF_MINUTE: Step = Step {
    id: "snowflake.time_diff_minute",
    meaning: "DATEDIFF(MINUTE, start, end): signed minute boundaries between TIMEs",
    lowering: |args, _, log| clock_difference(args, "MINUTE", TIME_DIFF_TYPE, log),
    result: |_| Ok(TIME_DIFF_TYPE),
    block: TIME_DIFF,
    ..TIME_DIFF_HOUR
};
/// Signed second boundaries between two clock readings.
pub(crate) const TIME_DIFF_SECOND: Step = Step {
    id: "snowflake.time_diff_second",
    meaning: "DATEDIFF(SECOND, start, end): signed second boundaries between TIMEs",
    lowering: |args, _, log| clock_difference(args, "SECOND", TIME_DIFF_TYPE, log),
    result: |_| Ok(TIME_DIFF_TYPE),
    block: TIME_DIFF,
    ..TIME_DIFF_HOUR
};
/// Signed millisecond boundaries between two clock readings.
pub(crate) const TIME_DIFF_MILLISECOND: Step = Step {
    id: "snowflake.time_diff_millisecond",
    meaning: "DATEDIFF(MILLISECOND, start, end): signed millisecond boundaries between TIMEs",
    lowering: |args, _, log| clock_difference(args, "MILLISECOND", TIME_DIFF_TYPE, log),
    result: |_| Ok(TIME_DIFF_TYPE),
    block: TIME_DIFF,
    ..TIME_DIFF_HOUR
};
/// Signed microsecond boundaries between two clock readings.
pub(crate) const TIME_DIFF_MICROSECOND: Step = Step {
    id: "snowflake.time_diff_microsecond",
    meaning: "DATEDIFF(MICROSECOND, start, end): signed microsecond boundaries between TIMEs",
    lowering: |args, _, log| {
        clock_difference(args, "MICROSECOND", TIME_DIFF_MICROSECONDS_TYPE, log)
    },
    result: |_| Ok(TIME_DIFF_MICROSECONDS_TYPE),
    block: TIME_DIFF,
    ..TIME_DIFF_HOUR
};

fn clock_text(
    args: &[String],
    format: TimeFormat,
    failure: TextFailure,
    log: &ProvenanceLog,
) -> Result<String, String> {
    let [text] = args else {
        return Err("a clock mask takes one text value".to_owned());
    };
    Ok(text_to_time(text, (format, 9), failure, log))
}

fn ymd(args: &[String], trying: bool, log: &ProvenanceLog) -> Result<String, String> {
    let [text] = args else {
        return Err("YYYY-MM-DD takes one text value".to_owned());
    };
    let format = DATE_FORMATS
        .iter()
        .find(|item| item.snowflake == YMD_MASK)
        .ok_or_else(|| "missing YYYY-MM-DD mask".to_owned())?;
    Ok(formatted_text_to_date(text, (format, trying), log))
}

fn clock_difference(
    args: &[String],
    unit: &str,
    ty: SnowflakeType,
    log: &ProvenanceLog,
) -> Result<String, String> {
    let [start, end] = args else {
        return Err("a clock difference takes two times".to_owned());
    };
    cast(&time_diff_value((start, end), unit, log)?, ty, log)
}

fn added(args: &[String], unit: &str, log: &ProvenanceLog) -> Result<String, String> {
    let [date, amount] = args else {
        return Err("DATEADD takes a date and an amount".to_owned());
    };
    date_add_value(date, (unit, amount), SnowflakeType::Date, log)
}

fn truncated(args: &[String], unit: &str, log: &ProvenanceLog) -> Result<String, String> {
    let [date] = args else {
        return Err("date truncation takes one date".to_owned());
    };
    date_trunc_value(date, unit, SnowflakeType::Date, log)
}
fn difference(args: &[String], unit: &str, log: &ProvenanceLog) -> Result<String, String> {
    let [start, end] = args else {
        return Err("a date difference takes two dates".to_owned());
    };
    let value = date_diff_value(
        (start, end),
        unit,
        (SnowflakeType::Date, SnowflakeType::Date),
        log,
    )?;
    cast(&value, DIFFERENCE_TYPE, log)
}

fn shift(args: &[String], log: &ProvenanceLog, direction: &str) -> Result<String, String> {
    let [date, day] = args else {
        return Err("a weekday shift takes a date and a weekday".to_owned());
    };
    log.building_block(WEEKDAY_SHIFT);
    Ok(weekday_shift(date, day, direction, &raised(INVALID_DAY)))
}

fn calendar_integer(
    args: &[String],
    (unit, ty): (&str, SnowflakeType),
    log: &ProvenanceLog,
) -> Result<String, String> {
    let [value] = args else {
        return Err("a calendar part takes one date or local timestamp".to_owned());
    };
    date_part_value(value, unit, ty, log)
}

fn part_number(args: &[String], precision: u8, log: &ProvenanceLog) -> Result<String, String> {
    let [value] = args else {
        return Err("a part cast takes one integer".to_owned());
    };
    cast(
        value,
        SnowflakeType::Number {
            precision,
            scale: 0,
        },
        log,
    )
}

fn calendar(
    args: &[String],
    unit: &str,
    precision: u8,
    log: &ProvenanceLog,
) -> Result<String, String> {
    let [date] = args else {
        return Err("a calendar part takes one date".to_owned());
    };
    let value = date_part_value(date, unit, SnowflakeType::Date, log)?;
    cast(
        &value,
        SnowflakeType::Number {
            precision,
            scale: 0,
        },
        log,
    )
}

fn epoch(args: &[String], scale: u8, log: &ProvenanceLog) -> Result<String, String> {
    let [units] = args else {
        return Err("an epoch conversion takes one count".to_owned());
    };
    Ok(epoch_to_timestamp(units, scale, log))
}
