//! Calendar steps over dates and text.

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

fn shift(args: &[String], direction: &str) -> Result<String, String> {
    let [date, day] = args else {
        return Err("a weekday shift takes a date and a weekday".to_owned());
    };
    Ok(weekday_shift(date, day, direction, &raised(INVALID_DAY)))
}
