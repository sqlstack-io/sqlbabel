//! Strict and nullable AUTO dates and timestamps, each owning its versioned DuckDB macro.
use crate::blocks::models::TextFailure;
use crate::macros::constants::{
    DATE_TEXT_V2, TIMESTAMP_TEXT_V1, TRY_DATE_TEXT_V2, TRY_TIMESTAMP_TEXT_V1,
    TRY_UTC_ZONED_TEXT_V1, TRY_ZONED_TEXT_V1, UTC_ZONED_TEXT_V1, ZONED_TEXT_V1,
};
use crate::steps::models::{Discharge, Guard, Operand, OperandType, Property, Step, StepTypes};
use crate::temporal::main::text_to_timestamp::text_to_timestamp;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

const AUTO_SPELLING: Guard = Guard {
    raises: "date_text_spelling#?: text in a spelling no recording shows Snowflake reading or rejecting",
    name: "unrecorded spelling",
    discharge: Discharge::Never,
};
/// Read a date from a recorded AUTO spelling or integer epoch count.
pub(crate) const AUTO_DATE: Step = Step {
    id: "snowflake.auto_date",
    meaning: "TO_DATE(text) with AUTO date spellings and integer epoch units selected by magnitude",
    block: DATE_TEXT_V2,
    guards: &[
        AUTO_SPELLING,
        Guard {
            name: "invalid date",
            raises: "sqlbabel:100040#?: Date is not recognized",
            discharge: Discharge::Never,
        },
    ],
    lowering: |args, _, log| auto_date(args, TextFailure::Text, log),
    operands: &[Operand {
        name: "text",
        ty: OperandType::Scalar("text"),
    }],
    types: StepTypes::Fixed,
    result: |_| Ok(SnowflakeType::Date),
    properties: &[Property::NullPropagating, Property::Deterministic],
};
/// Null impossible AUTO dates and timestamps, retaining the spelling guard.
pub(crate) const TRY_AUTO_DATE: Step = Step {
    id: "snowflake.try_auto_date",
    meaning: "TRY_TO_DATE(text) with AUTO parsing and NULL for impossible dates and known rejections",
    block: TRY_DATE_TEXT_V2,
    guards: &[AUTO_SPELLING],
    lowering: |args, _, log| auto_date(args, TextFailure::Null, log),
    ..AUTO_DATE
};

fn auto_date(args: &[String], failure: TextFailure, log: &ProvenanceLog) -> Result<String, String> {
    let [text] = args else {
        return Err("AUTO date takes one text value".to_owned());
    };
    Ok(text_to_timestamp(text, (failure, true), log))
}

const STAMP_RANGE: Guard = Guard {
    name: "timestamp range",
    raises: "timestamp_range#?: a timestamp Snowflake holds outside the nanosecond range of DuckDB",
    discharge: Discharge::Never,
};
const STAMP_INVALID: Guard = Guard {
    name: "invalid timestamp",
    raises: "sqlbabel:100035#?: Timestamp is not recognized",
    discharge: Discharge::Never,
};
const ZONE_RANGE: Guard = Guard {
    name: "offset range",
    raises: "date_text_spelling#?: an offset beyond the ones Snowflake was recorded reading",
    discharge: Discharge::Never,
};
const NONZERO: Guard = Guard {
    name: "nonzero offset",
    raises: "timestamp_tz_offset#?: TIMESTAMP_TZ text with an offset other than +00:00, whose wall time DuckDB does not keep",
    discharge: Discharge::Never,
};
fn stamp(args: &[String], name: &'static str, log: &ProvenanceLog) -> Result<String, String> {
    let [text] = args else {
        return Err("a timestamp read takes one text value".to_owned());
    };
    log.building_block(name);
    Ok(crate::macros::main::helper_call::helper_call(
        name,
        &[crate::raises::constants::UNIDENTIFIED_SITE, text],
    ))
}
/// AUTO text: read a wall timestamp, ignoring any written offset.
pub(crate) const AUTO_STAMP: Step = Step {
    id: "snowflake.auto_stamp",
    meaning: "AUTO: read a wall timestamp, ignoring any written offset; invalid fields raise",
    block: TIMESTAMP_TEXT_V1,
    guards: &[AUTO_SPELLING, STAMP_RANGE, STAMP_INVALID],
    lowering: |args, _, log| stamp(args, TIMESTAMP_TEXT_V1, log),
    result: |_| Ok(SnowflakeType::TimestampNtz { precision: 9 }),
    ..AUTO_DATE
};
/// AUTO text: read a wall timestamp, ignoring any written offset.
pub(crate) const TRY_AUTO_STAMP: Step = Step {
    id: "snowflake.try_auto_stamp",
    meaning: "AUTO: read a wall timestamp, ignoring any written offset; known failures return NULL",
    block: TRY_TIMESTAMP_TEXT_V1,
    guards: &[AUTO_SPELLING, STAMP_RANGE],
    lowering: |args, _, log| stamp(args, TRY_TIMESTAMP_TEXT_V1, log),
    result: |_| Ok(SnowflakeType::TimestampNtz { precision: 9 }),
    ..AUTO_DATE
};
/// AUTO text: subtract the written offset to return an instant as UTC wall time.
pub(crate) const AUTO_INSTANT: Step = Step {
    id: "snowflake.auto_instant",
    meaning: "AUTO: subtract the written offset to return an instant as UTC wall time; invalid fields raise",
    block: ZONED_TEXT_V1,
    guards: &[AUTO_SPELLING, STAMP_RANGE, ZONE_RANGE, STAMP_INVALID],
    lowering: |args, _, log| stamp(args, ZONED_TEXT_V1, log),
    result: |_| Ok(SnowflakeType::TimestampNtz { precision: 9 }),
    ..AUTO_DATE
};
/// AUTO text: subtract the written offset to return an instant as UTC wall time.
pub(crate) const TRY_AUTO_INSTANT: Step = Step {
    id: "snowflake.try_auto_instant",
    meaning: "AUTO: subtract the written offset to return an instant as UTC wall time; known failures return NULL",
    block: TRY_ZONED_TEXT_V1,
    guards: &[AUTO_SPELLING, STAMP_RANGE, ZONE_RANGE],
    lowering: |args, _, log| stamp(args, TRY_ZONED_TEXT_V1, log),
    result: |_| Ok(SnowflakeType::TimestampNtz { precision: 9 }),
    ..AUTO_DATE
};
/// AUTO text: read an instant whose written offset must be zero.
pub(crate) const AUTO_UTC_STAMP: Step = Step {
    id: "snowflake.auto_utc_stamp",
    meaning: "AUTO: read an instant whose written offset must be zero; invalid fields raise",
    block: UTC_ZONED_TEXT_V1,
    guards: &[
        AUTO_SPELLING,
        STAMP_RANGE,
        ZONE_RANGE,
        NONZERO,
        STAMP_INVALID,
    ],
    lowering: |args, _, log| stamp(args, UTC_ZONED_TEXT_V1, log),
    result: |_| Ok(SnowflakeType::TimestampNtz { precision: 9 }),
    ..AUTO_DATE
};
/// AUTO text: read an instant whose written offset must be zero.
pub(crate) const TRY_AUTO_UTC_STAMP: Step = Step {
    id: "snowflake.try_auto_utc_stamp",
    meaning: "AUTO: read an instant whose written offset must be zero; known failures return NULL",
    block: TRY_UTC_ZONED_TEXT_V1,
    guards: &[AUTO_SPELLING, STAMP_RANGE, ZONE_RANGE, NONZERO],
    lowering: |args, _, log| stamp(args, TRY_UTC_ZONED_TEXT_V1, log),
    result: |_| Ok(SnowflakeType::TimestampNtz { precision: 9 }),
    ..AUTO_DATE
};
