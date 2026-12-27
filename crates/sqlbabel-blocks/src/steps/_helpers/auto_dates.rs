//! Strict and nullable AUTO dates, each owning its versioned DuckDB macro.
use crate::blocks::models::TextFailure;
use crate::macros::constants::{DATE_TEXT_V2, TRY_DATE_TEXT_V2};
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
/// Null impossible AUTO dates, retaining the spelling guard.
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
