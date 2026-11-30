//! `analyze_effect`: parse an effect case's SQLite setup and statements, then convert them and its probes to DuckDB, or refuse.

use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::refuse_unparsed::refuse_unparsed;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::sqlite::parse::main::parse::parse;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::tokens::errors::ParseFailure;
use sqlbabel_syntax::tokens::models::SourceLines;

use crate::sqlite::conversion::main::_convert_effect::convert_effect;
use crate::sqlite::conversion::models::{ConvertedEffect, EffectProbe};

/// The DuckDB setup, statements and probes of an effect case: `setup` and `statements` each one SQLite statement, run in order, each parameter marker written as the literal `bindings` bind it to; each binding must name a marker of some statement.
pub fn analyze_effect(
    (setup, statements): (&[String], &[String]),
    probes: &[EffectProbe],
    bindings: &[(String, String)],
) -> Result<ConvertedEffect, Refusal> {
    let read = |sources: &[String]| -> Result<Vec<(Expression, String)>, Refusal> {
        sources.iter().map(|sql| sourced(sql)).collect()
    };
    convert_effect((&read(setup)?, &read(statements)?), probes, bindings)
}

/// The one statement `sql` holds, with its text.
fn sourced(sql: &str) -> Result<(Expression, String), Refusal> {
    Ok((one_statement(sql)?, sql.to_owned()))
}

/// The one statement `sql` holds, read whole by the parser; a statement kept as a gap is refused.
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
