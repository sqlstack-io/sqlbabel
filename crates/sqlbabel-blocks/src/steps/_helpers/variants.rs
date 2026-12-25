//! The steps over VARIANT, ARRAY and OBJECT values.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::semi_structured::constants::{
    JSON_ARRAY_CONTAINS, JSON_ARRAY_SIZE, JSON_OUTPUT, JSON_TEXT,
};
use crate::semi_structured::main::json_output::json_output;
use crate::semi_structured::main::json_text::json_text;
use crate::steps::models::{Discharge, Guard, Operand, OperandType, Property, Step, StepTypes};
use crate::variants::main::json_array_contains::json_array_contains;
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
    types: StepTypes::Fixed,
    lowering: array_size,
    result: array_size_type,
    guards: &[],
    properties: &[Property::NullPropagating, Property::Deterministic],
};

/// `ARRAY_CONTAINS(value, array)`: whether the array holds the value; NULL when either is SQL NULL, and a raise for an operand other than an array or a comparison DuckDB's JSON text cannot decide.
pub(crate) const ARRAY_CONTAINS: Step = Step {
    id: "snowflake.array_contains",
    meaning: "ARRAY_CONTAINS(value, array): whether VARIANT array holds VARIANT value, compared as JSON text; SQL NULL in either gives NULL; an array operand other than an array raises, and so does an object, array or double needle, or an array holding a double other than a short fraction",
    operands: &[
        Operand {
            name: "value",
            ty: OperandType::Scalar("variant"),
        },
        Operand {
            name: "array",
            ty: OperandType::Scalar("variant"),
        },
    ],
    block: JSON_ARRAY_CONTAINS,
    types: StepTypes::Fixed,
    lowering: array_contains,
    result: array_contains_type,
    guards: &[
        Guard {
            name: "array operand other than an array",
            raises: "json_fidelity#?: ARRAY_CONTAINS of a value other than an array",
            discharge: Discharge::Never,
        },
        Guard {
            name: "decimal or nested comparison",
            raises: "json_fidelity#?: ARRAY_CONTAINS comparing decimal or nested values",
            discharge: Discharge::Never,
        },
    ],
    properties: &[Property::NullPropagating, Property::Deterministic],
};

/// A VARIANT result column as Snowflake returns it: its JSON text with every object's keys in byte order.
pub(crate) const VARIANT_OUTPUT: Step = Step {
    id: "snowflake.json_output",
    meaning: "a VARIANT result column as Snowflake returns it, over VARIANT text as DuckDB's json() writes it: the value's JSON text with every object's keys in byte order at every depth, each token as written, DEL as \\u007f and \\u escapes in lower case; SQL NULL gives NULL; an object out of key order in a value holding an integer outside -2^63..2^64-1 or a number past the double range raises",
    operands: &[Operand {
        name: "value",
        ty: OperandType::Scalar("variant"),
    }],
    block: JSON_OUTPUT,
    types: StepTypes::Fixed,
    lowering: output,
    result: output_type,
    guards: &[Guard {
        name: "object whose keys DuckDB sorts only by rewriting a number",
        raises: "json_fidelity#?: an object whose keys DuckDB could sort only by rewriting a number",
        discharge: Discharge::Never,
    }],
    properties: &[Property::NullPropagating, Property::Deterministic],
};

/// `v::VARCHAR` of a VARIANT: a string unquoted, JSON null as NULL, other values as their JSON text with every object's keys in byte order.
pub(crate) const VARIANT_TEXT: Step = Step {
    id: "snowflake.variant_text",
    meaning: "v::VARCHAR of a VARIANT, over VARIANT text as DuckDB's json() writes it: SQL NULL and JSON null give NULL, a string its decoded text, a number or boolean its JSON text, and an object or array its JSON text with every object's keys in byte order at every depth, each token as written, DEL as \\u007f and \\u escapes in lower case; an object out of key order in a value holding an integer outside -2^63..2^64-1 or a number past the double range raises",
    operands: &[Operand {
        name: "value",
        ty: OperandType::Scalar("variant"),
    }],
    block: JSON_TEXT,
    types: StepTypes::Fixed,
    lowering: text,
    result: text_type,
    guards: &[Guard {
        name: "object whose keys DuckDB sorts only by rewriting a number",
        raises: "json_fidelity#?: an object whose keys DuckDB could sort only by rewriting a number",
        discharge: Discharge::Never,
    }],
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
fn array_size(
    operands: &[String],
    _: &[SnowflakeType],
    log: &ProvenanceLog,
) -> Result<String, String> {
    Ok(json_array_size(&operands[0], log))
}

/// The result of ARRAY_CONTAINS, BOOLEAN, for two semi-structured operands.
fn array_contains_type(operands: &[SnowflakeType]) -> Result<SnowflakeType, String> {
    match operands {
        [
            SnowflakeType::SemiStructured | SnowflakeType::Null,
            SnowflakeType::SemiStructured | SnowflakeType::Null,
        ] => Ok(SnowflakeType::Boolean),
        _ => Err("ARRAY_CONTAINS takes a VARIANT value and a VARIANT array".to_owned()),
    }
}

/// The json_array_contains block over its two operands.
fn array_contains(
    operands: &[String],
    _: &[SnowflakeType],
    log: &ProvenanceLog,
) -> Result<String, String> {
    Ok(json_array_contains((&operands[0], &operands[1]), log))
}

/// The result of a VARIANT output column, VARIANT.
fn output_type(operands: &[SnowflakeType]) -> Result<SnowflakeType, String> {
    match operands {
        [SnowflakeType::SemiStructured | SnowflakeType::Null] => Ok(SnowflakeType::SemiStructured),
        _ => Err("a VARIANT output column takes one VARIANT, ARRAY or OBJECT".to_owned()),
    }
}

/// The json_output block over its one operand.
fn output(operands: &[String], _: &[SnowflakeType], log: &ProvenanceLog) -> Result<String, String> {
    Ok(json_output(&operands[0], log))
}

/// The result of `::VARCHAR` of a VARIANT, VARCHAR.
fn text_type(operands: &[SnowflakeType]) -> Result<SnowflakeType, String> {
    match operands {
        [SnowflakeType::SemiStructured | SnowflakeType::Null] => Ok(SnowflakeType::Varchar),
        _ => Err("::VARCHAR of a VARIANT takes one VARIANT, ARRAY or OBJECT".to_owned()),
    }
}

/// The json_text block over its one operand.
fn text(operands: &[String], _: &[SnowflakeType], log: &ProvenanceLog) -> Result<String, String> {
    Ok(json_text(&operands[0], log))
}
