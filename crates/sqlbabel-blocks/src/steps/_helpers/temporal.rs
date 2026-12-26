//! Calendar steps over dates and text.

use crate::blocks::constants::{DATE_DIFF, DATE_PART, DATE_TRUNC};
use crate::blocks::main::cast::cast;
use crate::temporal::main::date_diff_value::date_diff_value;
use crate::temporal::main::date_part_value::date_part_value;
use crate::temporal::main::date_trunc_value::date_trunc_value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::raises::main::raised::raised;
use crate::steps::models::{Discharge, Guard, Operand, OperandType, Property, Step, StepTypes};
use crate::weekdays::main::weekday_shift::weekday_shift;

const INVALID_DAY: &str = "sqlbabel:100059#?: Weekday is not recognized";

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
