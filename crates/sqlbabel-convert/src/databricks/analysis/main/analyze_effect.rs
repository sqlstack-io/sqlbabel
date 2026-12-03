//! `analyze_effect`: parse an effect case's Databricks setup and statements, then convert them and its probes to DuckDB, or refuse.

use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::refuse_unparsed::refuse_unparsed;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::databricks::parse::main::parse::parse;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_syntax::tokens::errors::ParseFailure;
use sqlbabel_syntax::tokens::models::SourceLines;

use crate::databricks::conversion::constants::EXECUTE_IMMEDIATE;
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

/// The one statement `sql` holds, read whole by the parser; for `EXECUTE IMMEDIATE 'statement'`, the statement it runs.
fn one_statement(sql: &str) -> Result<Expression, Refusal> {
    let statement = parsed_statement(sql)?;
    match immediate(&statement)? {
        None => Ok(statement),
        Some(inner) if immediate(&inner)?.is_none() => Ok(inner),
        Some(_) => Err(missing(
            Construct::new(ConstructFamily::Node, "utility_statement"),
            "no rule converts EXECUTE IMMEDIATE of EXECUTE IMMEDIATE".to_owned(),
        )),
    }
}

/// The one statement `sql` holds, read whole by the parser.
fn parsed_statement(sql: &str) -> Result<Expression, Refusal> {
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

/// The statement `EXECUTE IMMEDIATE 'statement'` runs, which Databricks runs as if written in its place; `None` for any other statement. EXECUTE IMMEDIATE of anything but one string literal, or with `USING` or `INTO`, is refused.
fn immediate(statement: &Expression) -> Result<Option<Expression>, Refusal> {
    let Expression::UtilityStatement(utility) = statement else {
        return Ok(None);
    };
    if utility.kind != EXECUTE_IMMEDIATE {
        return Ok(None);
    }
    match (
        utility.options.as_slice(),
        utility.operands.as_slice(),
        &utility.into,
    ) {
        ([], [Expression::Literal(literal)], None) if let Literal::String(sql) = &**literal => {
            parsed_statement(sql).map(Some)
        }
        _ => Err(missing(
            Construct::new(ConstructFamily::Node, "utility_statement"),
            "no rule converts EXECUTE IMMEDIATE of anything but one string literal".to_owned(),
        )),
    }
}
