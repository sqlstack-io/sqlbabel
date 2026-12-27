//! Calendar steps over dates and text.

use crate::blocks::constants::{DATE_ADD, DATE_ADD_AMOUNT, DATE_DIFF, DATE_PART, DATE_TRUNC};
use crate::blocks::main::cast::cast;
use crate::temporal::constants::DATE_FROM_PARTS;
use crate::temporal::main::date_add_amount::date_add_amount;
use crate::temporal::main::date_add_value::date_add_value;
use crate::temporal::main::date_diff_value::date_diff_value;
use crate::temporal::main::date_from_parts::date_from_parts;
use crate::temporal::main::date_part_value::date_part_value;
use crate::temporal::main::date_trunc_value::date_trunc_value;
use crate::times::constants::TIME_DIFF;
use crate::times::main::time_diff_value::time_diff_value;
use crate::times::main::written_clock_text::written_clock_text;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::constants::{
    TIME_DIFF_MICROSECONDS_TYPE, TIME_DIFF_TYPE,
};
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::raises::main::raised::raised;
use crate::steps::models::{Discharge, Guard, Operand, OperandType, Property, Step, StepTypes};
use crate::weekdays::main::weekday_shift::weekday_shift;

const INVALID_DAY: &str = "sqlbabel:100059#?: Weekday is not recognized";

/// Preserve all nine wall-clock digits of a validated, explicitly offset timestamp.
pub(crate) const OFFSET_TEXT: Step = Step {
    id: "snowflake.offset_text",
    meaning: "TO_CHAR with FF9 TZH:TZM on validated YYYY-MM-DD HH:MM:SS[.fraction] ±HH[:]MM text in TIMESTAMP_NS range, writing either zero offset as Z",
    operands: &[Operand {
        name: "stamp",
        ty: OperandType::Scalar("text"),
    }],
    block: "duckdb.offset_text",
    types: StepTypes::Fixed,
    lowering: |args, _, _| {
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
    block: "duckdb.weekday_shift",
    types: StepTypes::Fixed,
    lowering: |args, _, _| shift(args, "+"),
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
    lowering: |args, _, _| shift(args, "-"),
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
    ..DATE_YEAR
};

/// The day of the month of a DATE.
pub(crate) const DATE_DAY: Step = Step {
    id: "snowflake.date_day",
    meaning: "DATE_PART(DAY, date): the day of the month",
    lowering: |args, _, log| calendar(args, "DAY", 2, log),
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 2,
            scale: 0,
        })
    },
    ..DATE_YEAR
};

/// The ISO week of a DATE.
pub(crate) const DATE_WEEK: Step = Step {
    id: "snowflake.date_week",
    meaning: "DATE_PART(WEEK, date): the ISO week",
    lowering: |args, _, log| calendar(args, "WEEK", 2, log),
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 2,
            scale: 0,
        })
    },
    ..DATE_YEAR
};

/// The ISO week year of a DATE.
pub(crate) const DATE_YEAROFWEEK: Step = Step {
    id: "snowflake.date_isoyear",
    meaning: "DATE_PART(YEAROFWEEK, date): the ISO week year",
    lowering: |args, _, log| calendar(args, "YEAROFWEEK", 4, log),
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 4,
            scale: 0,
        })
    },
    ..DATE_YEAR
};

/// The weekday from Sunday 0 to Saturday 6 of a DATE.
pub(crate) const DATE_DAYOFWEEK: Step = Step {
    id: "snowflake.date_dow",
    meaning: "DATE_PART(DAYOFWEEK, date): the weekday from Sunday 0 to Saturday 6",
    lowering: |args, _, log| calendar(args, "DAYOFWEEK", 2, log),
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 2,
            scale: 0,
        })
    },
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
    ..DATE_YEAR
};

/// The day of the year starting at 1 of a DATE.
pub(crate) const DATE_DAYOFYEAR: Step = Step {
    id: "snowflake.date_doy",
    meaning: "DATE_PART(DAYOFYEAR, date): the day of the year starting at 1",
    lowering: |args, _, log| calendar(args, "DAYOFYEAR", 4, log),
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 4,
            scale: 0,
        })
    },
    ..DATE_YEAR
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
    ..TRUNC_YEAR
};
/// Signed quarter boundaries between DATEs.
pub(crate) const DIFF_QUARTER: Step = Step {
    id: "snowflake.diff_quarter",
    meaning: "DATEDIFF(QUARTER, start, end): signed quarter boundaries crossed",
    lowering: |args, _, log| difference(args, "QUARTER", log),
    ..DIFF_YEAR
};
/// The start of the month containing a DATE.
pub(crate) const TRUNC_MONTH: Step = Step {
    id: "snowflake.trunc_month",
    meaning: "DATE_TRUNC(MONTH, date): the first day of the month",
    lowering: |args, _, log| truncated(args, "MONTH", log),
    ..TRUNC_YEAR
};
/// Signed month boundaries between DATEs.
pub(crate) const DIFF_MONTH: Step = Step {
    id: "snowflake.diff_month",
    meaning: "DATEDIFF(MONTH, start, end): signed month boundaries crossed",
    lowering: |args, _, log| difference(args, "MONTH", log),
    ..DIFF_YEAR
};
/// The start of the week containing a DATE.
pub(crate) const TRUNC_WEEK: Step = Step {
    id: "snowflake.trunc_week",
    meaning: "DATE_TRUNC(WEEK, date): the first day of the week starting Monday",
    lowering: |args, _, log| truncated(args, "WEEK", log),
    ..TRUNC_YEAR
};
/// Signed week boundaries between DATEs.
pub(crate) const DIFF_WEEK: Step = Step {
    id: "snowflake.diff_week",
    meaning: "DATEDIFF(WEEK, start, end): signed week boundaries crossed (Monday starts a week)",
    lowering: |args, _, log| difference(args, "WEEK", log),
    ..DIFF_YEAR
};
/// The start of the day containing a DATE.
pub(crate) const TRUNC_DAY: Step = Step {
    id: "snowflake.trunc_day",
    meaning: "DATE_TRUNC(DAY, date): the first day of the day",
    lowering: |args, _, log| truncated(args, "DAY", log),
    ..TRUNC_YEAR
};
/// Signed day boundaries between DATEs.
pub(crate) const DIFF_DAY: Step = Step {
    id: "snowflake.diff_day",
    meaning: "DATEDIFF(DAY, start, end): signed day boundaries crossed",
    lowering: |args, _, log| difference(args, "DAY", log),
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
        ty: OperandType::Scalar("number(38,0)"),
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
    ..ADD_YEAR
};
/// A DATE moved by whole months.
pub(crate) const ADD_MONTH: Step = Step {
    id: "snowflake.add_months",
    meaning: "DATEADD(MONTH, amount, date): move by whole months with month-end clamping",
    lowering: |args, _, log| added(args, "MONTH", log),
    ..ADD_YEAR
};
/// A DATE moved by whole weeks.
pub(crate) const ADD_WEEK: Step = Step {
    id: "snowflake.add_weeks",
    meaning: "DATEADD(WEEK, amount, date): move by whole weeks",
    lowering: |args, _, log| added(args, "WEEK", log),
    ..ADD_YEAR
};
/// A DATE moved by whole days.
pub(crate) const ADD_DAY: Step = Step {
    id: "snowflake.add_days",
    meaning: "DATEADD(DAY, amount, date): move by whole days",
    lowering: |args, _, log| added(args, "DAY", log),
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
    ..TIME_DIFF_HOUR
};
/// Signed second boundaries between two clock readings.
pub(crate) const TIME_DIFF_SECOND: Step = Step {
    id: "snowflake.time_diff_second",
    meaning: "DATEDIFF(SECOND, start, end): signed second boundaries between TIMEs",
    lowering: |args, _, log| clock_difference(args, "SECOND", TIME_DIFF_TYPE, log),
    result: |_| Ok(TIME_DIFF_TYPE),
    ..TIME_DIFF_HOUR
};
/// Signed millisecond boundaries between two clock readings.
pub(crate) const TIME_DIFF_MILLISECOND: Step = Step {
    id: "snowflake.time_diff_millisecond",
    meaning: "DATEDIFF(MILLISECOND, start, end): signed millisecond boundaries between TIMEs",
    lowering: |args, _, log| clock_difference(args, "MILLISECOND", TIME_DIFF_TYPE, log),
    result: |_| Ok(TIME_DIFF_TYPE),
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
    ..TIME_DIFF_HOUR
};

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

fn shift(args: &[String], direction: &str) -> Result<String, String> {
    let [date, day] = args else {
        return Err("a weekday shift takes a date and a weekday".to_owned());
    };
    Ok(weekday_shift(date, day, direction, &raised(INVALID_DAY)))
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
