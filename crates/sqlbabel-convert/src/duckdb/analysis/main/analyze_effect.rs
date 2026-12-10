//! `analyze_effect`: parse an effect case's DuckDB setup and statements, then convert them and its probes to BigQuery, or refuse.

use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::refuse_unparsed::refuse_unparsed;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::duckdb::parse;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::tokens::errors::ParseFailure;
use sqlbabel_syntax::tokens::models::SourceLines;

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

/// The one statement `sql` holds, read whole by the parser.
fn one_statement(sql: &str) -> Result<Expression, Refusal> {
    let construct = || Construct::new(ConstructFamily::Node, "statement");
    let parsed = parse(sql).map_err(|error| {
        refuse_unparsed(
            &ParseFailure {
                message: error.message,
                location: None,
            },
            &SourceLines::new(sql),
        )
    })?;
    if !parsed.gaps.is_empty() {
        return Err(missing(
            construct(),
            "the parser kept part of the statement outside the tree".to_owned(),
        ));
    }
    let mut statements = parsed.statements.into_iter();
    match (statements.next(), statements.next()) {
        (Some(statement), None) => Ok(statement),
        _ => Err(missing(
            construct(),
            "each effect statement is one statement".to_owned(),
        )),
    }
}
