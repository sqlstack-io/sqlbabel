//! `analyze_effect`: parse an effect case's BigQuery setup and statements, then convert them and its probes to DuckDB, or refuse.

use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::bigquery::analysis::_helpers::statements::one_statement;
use crate::bigquery::conversion::main::_convert_effect::convert_effect;
use crate::bigquery::conversion::models::{ConvertedEffect, EffectProbe};

/// The DuckDB setup, statements and probes of an effect case: `setup` and `statements` each one BigQuery statement, run in order.
pub fn analyze_effect(
    (setup, statements): (&[String], &[String]),
    probes: &[EffectProbe],
) -> Result<ConvertedEffect, Refusal> {
    let parsed = |sources: &[String]| -> Result<Vec<Expression>, Refusal> {
        sources.iter().map(|sql| one_statement(sql)).collect()
    };
    convert_effect((&parsed(setup)?, &parsed(statements)?), probes)
}
