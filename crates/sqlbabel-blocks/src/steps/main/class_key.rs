//! `class_key`: the key of the type class one tuple of a NUMBER step's operand types falls in for a writer.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::steps::main::class_text::class_text;
use crate::steps::models::{Step, WidthThresholds};

/// The key of the class of operand `types` of NUMBER step `step` for a writer that lowers them to `writer` and whose storage changes at `widths`: the step id, the structure ([`class_text`]) of the step's DuckDB lowering and of `writer`, and the widths, so a change to any gives a new class. `None` when the step's DuckDB lowering refuses `types`.
pub fn class_key(
    step: &Step,
    types: &[SnowflakeType],
    writer: &str,
    widths: &WidthThresholds,
) -> Option<String> {
    let names: Vec<String> = step
        .operands
        .iter()
        .map(|operand| format!("{{{}}}", operand.name))
        .collect();
    let duckdb = (step.lowering)(&names, types, &ProvenanceLog::default()).ok()?;
    Some(format!(
        "step {}\nduckdb {}\nwriter {}\nprecision widths {:?}\nscale widths {:?}",
        step.id,
        class_text(&duckdb),
        class_text(writer),
        widths.precision,
        widths.scale
    ))
}
