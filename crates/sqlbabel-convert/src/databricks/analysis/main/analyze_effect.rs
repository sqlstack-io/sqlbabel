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
    let setup: Vec<Expression> = setup
        .iter()
        .map(|sql| one_statement(sql))
        .collect::<Result<_, _>>()?;
    let statements: Vec<Expression> = statements
        .iter()
        .map(|sql| one_statement(sql))
        .collect::<Result<_, _>>()?;
    convert_effect((&setup, &statements), probes, returning)
}
