//! `analyze_effect`: parse an effect case's DuckDB setup and statements, then convert them and its probes to BigQuery, or refuse.

use crate::duckdb::analysis::_helpers::one_statement::one_statement;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::main::_convert_effect::convert_effect;
use crate::duckdb::conversion::models::{ConvertedEffect, DuckdbOptions};

/// The BigQuery setup, statements and probes of an effect case: `setup` and `statements` each one DuckDB statement, run in order, and `probes` the tables whose rows are read before and after the statements.
pub fn analyze_effect(
    (setup, statements): (&[String], &[String]),
    probes: &[String],
    options: DuckdbOptions,
) -> Result<ConvertedEffect, Refusal> {
    let setup: Vec<Expression> = setup
        .iter()
        .map(|sql| one_statement(sql))
        .collect::<Result<_, _>>()?;
    let statements: Vec<Expression> = statements
        .iter()
        .map(|sql| one_statement(sql))
        .collect::<Result<_, _>>()?;
    convert_effect((&setup, &statements), probes, options)
}
