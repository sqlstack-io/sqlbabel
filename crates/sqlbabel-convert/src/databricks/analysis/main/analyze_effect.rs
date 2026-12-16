//! `analyze_effect`: parse an effect case's Databricks setup and statements, then convert them and its probes to DuckDB, or refuse.

use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::databricks::analysis::_helpers::statements::one_statement;
use crate::databricks::conversion::main::_convert_effect::convert_effect;
use crate::databricks::conversion::models::{ConvertedEffect, EffectProbe};

/// The DuckDB setup, statements and probes of an effect case: `setup` and `statements` each one Databricks statement, run in order; with `returning`, each statement also returns the rows Databricks returns for it.
pub fn analyze_effect(
    (setup, statements): (&[String], &[String]),
    probes: &[EffectProbe],
    returning: bool,
) -> Result<ConvertedEffect, Refusal> {
    convert_effect((&parsed(setup)?, &parsed(statements)?), probes, returning)
}

/// SHOW CREATE TABLE returns a view's query as written, including its original spacing.
fn parsed(statements: &[String]) -> Result<Vec<(Expression, &str)>, Refusal> {
    statements
        .iter()
        .map(|sql| Ok((one_statement(sql)?, sql.as_str())))
        .collect()
}
