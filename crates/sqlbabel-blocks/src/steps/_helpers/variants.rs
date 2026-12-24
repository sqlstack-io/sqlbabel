//! The steps over VARIANT, ARRAY and OBJECT values.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::semi_structured::constants::JSON_ARRAY_SIZE;
use crate::steps::models::{Operand, OperandType, Property, Step};
use crate::variants::main::json_array_size::json_array_size;

/// `ARRAY_SIZE(v)`: the length of an array; NULL, JSON null and any value other than an array give NULL.
pub(crate) const ARRAY_SIZE: Step = Step {
    id: "snowflake.array_size",
    meaning: "ARRAY_SIZE(v): the number of elements of array v as NUMBER(9,0); SQL NULL, JSON null and values other than arrays give NULL",
    operands: &[Operand {
        name: "array",
        ty: OperandType::Scalar("variant"),
    }],
    block: JSON_ARRAY_SIZE,
    lowering: array_size,
    result: array_size_type,
    guards: &[],
    properties: &[Property::NullPropagating, Property::Deterministic],
};

/// The result of ARRAY_SIZE, NUMBER(9,0), for one semi-structured operand.
fn array_size_type(operands: &[SnowflakeType]) -> Result<SnowflakeType, String> {
    match operands {
        [SnowflakeType::SemiStructured | SnowflakeType::Null] => Ok(SnowflakeType::Number {
            precision: 9,
            scale: 0,
        }),
        _ => Err("ARRAY_SIZE takes one VARIANT, ARRAY or OBJECT".to_owned()),
    }
}

/// The json_array_size block over its one operand.
fn array_size(operands: &[String], log: &ProvenanceLog) -> String {
    json_array_size(&operands[0], log)
}
