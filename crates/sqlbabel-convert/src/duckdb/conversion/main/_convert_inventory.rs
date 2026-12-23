//! Require an independently parseable Databricks statement for each catalogue step.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::effects::{checked, unsupported};
use crate::duckdb::conversion::models::ConvertedEffect;

pub(in crate::duckdb) fn convert_inventory(
    program: Option<ConvertedEffect>,
) -> Result<ConvertedEffect, Refusal> {
    let program = program.ok_or_else(|| unsupported("expected a closed relation inventory"))?;
    for sql in program
        .setup
        .iter()
        .chain(&program.statements)
        .chain(&program.probes)
    {
        checked(sql.clone())?;
    }
    Ok(program)
}
