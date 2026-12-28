//! Closed catalogue programs. The operand holds the entire setup and its consuming read.

use crate::blocks::constants::CLOSED_CATALOGUE;
use crate::steps::models::{Operand, OperandType, Step, StepTypes};

pub(crate) const TABLE: Step = Step {
    id: "snowflake.catalogue_table",
    meaning: "Read the tables, views or tags defined by a local table setup",
    operands: &[Operand {
        name: "program",
        ty: OperandType::Scalar("catalogue_program"),
    }],
    block: CLOSED_CATALOGUE,
    types: StepTypes::Fixed,
    lowering: |args, _, _| {
        let [program] = args else {
            return Err("expected one catalogue program".into());
        };
        let input: serde_json::Value = serde_json::from_str(program).map_err(|e| e.to_string())?;
        let setup: Vec<String> =
            serde_json::from_value(input["setup"].clone()).map_err(|e| e.to_string())?;
        let read = input["read"].as_str().ok_or("missing catalogue read")?;
        if setup.is_empty() || read.is_empty() {
            return Err("empty catalogue setup or read".into());
        }
        Ok(format!("{};\n{read};", setup.join(";\n")))
    },
    result: |_| Err("a catalogue program returns a relation".into()),
    guards: &[],
    properties: &[],
};

pub(crate) const DATABASE: Step = Step {
    id: "snowflake.catalogue_database",
    meaning: "Read the current schema or a tag in a local database",
    block: CLOSED_CATALOGUE,
    ..TABLE
};
pub(crate) const MACRO: Step = Step {
    id: "snowflake.catalogue_macro",
    meaning: "Read a local function's metadata or tag",
    block: CLOSED_CATALOGUE,
    ..TABLE
};
pub(crate) const SEQUENCE: Step = Step {
    id: "snowflake.catalogue_sequence",
    meaning: "Read a local sequence's start, interval and ordering",
    block: CLOSED_CATALOGUE,
    ..TABLE
};
pub(crate) const STAGE: Step = Step {
    id: "snowflake.catalogue_stage",
    meaning: "Read a local stage, file format or tag",
    block: CLOSED_CATALOGUE,
    ..TABLE
};
pub(crate) const TYPE: Step = Step {
    id: "snowflake.catalogue_type",
    meaning: "Read a local type's existence and comment",
    block: CLOSED_CATALOGUE,
    ..TABLE
};
pub(crate) const VARIABLE: Step = Step {
    id: "snowflake.catalogue_variable",
    meaning: "Read variables after a local sequence of assignments and resets",
    block: CLOSED_CATALOGUE,
    ..TABLE
};
