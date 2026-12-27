//! Text operations on two strings, propagating NULL from either operand.

use crate::blocks::constants::NULL_PROPAGATING_CONCAT;
use crate::blocks::main::null_propagating_concat::null_propagating_concat;
use crate::steps::models::{Operand, OperandType, Property, Step, StepTypes};
use crate::text::constants::CHARACTER_EDIT_DISTANCE;
use crate::text::main::character_edit_distance::character_edit_distance;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

pub(crate) const CONCAT: Step = Step {
    id: "snowflake.concat_text",
    meaning: "CONCAT of two strings, NULL if either string is NULL",
    operands: &[
        Operand {
            name: "a",
            ty: OperandType::Scalar("text"),
        },
        Operand {
            name: "b",
            ty: OperandType::Scalar("text"),
        },
    ],
    types: StepTypes::Fixed,
    block: NULL_PROPAGATING_CONCAT,
    lowering: |args, _, log| Ok(null_propagating_concat(args, log)),
    result: |_| Ok(SnowflakeType::Varchar),
    guards: &[],
    properties: &[Property::NullPropagating, Property::Deterministic],
};

pub(crate) const DISTANCE: Step = Step {
    id: "snowflake.edit_distance",
    meaning: "EDITDISTANCE over Unicode code points as NUMBER(9,0), without a maximum",
    block: CHARACTER_EDIT_DISTANCE,
    lowering: |args, _, log| {
        let [left, right] = args else {
            return Err("EDITDISTANCE requires two strings".to_owned());
        };
        let distance = character_edit_distance(left, right, log);
        Ok(format!("CAST({distance} AS DECIMAL(9,0))"))
    },
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 9,
            scale: 0,
        })
    },
    ..CONCAT
};
