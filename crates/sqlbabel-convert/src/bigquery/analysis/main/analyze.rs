//! `analyze`: parse BigQuery GoogleSQL, then convert its one statement or refuse.

use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::refuse_unparsed::refuse_unparsed;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::bigquery::parse;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::tokens::errors::ParseFailure;
use sqlbabel_syntax::tokens::models::SourceLines;

use crate::bigquery::conversion::main::_convert_statement::convert_statement;
use crate::bigquery::conversion::models::Converted;

/// The DuckDB conversion of `sql`, which must be one BigQuery statement the parser reads whole.
pub fn analyze(sql: &str) -> Result<Converted, Refusal> {
    convert_statement(&one_statement(sql)?)
}

/// The tree of `sql`, which must be one BigQuery statement the parser reads whole.
pub(crate) fn one_statement(sql: &str) -> Result<Expression, Refusal> {
    let mut parsed = parse(sql).map_err(|error| {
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
            statement_construct(),
            "the parser kept part of the statement outside the tree".to_owned(),
        ));
    }
    match parsed.statements.len() {
        1 => Ok(parsed.statements.swap_remove(0)),
        count => Err(missing(
            statement_construct(),
            format!("a conversion reads one statement, not {count}"),
        )),
    }
}

fn statement_construct() -> Construct {
    Construct::new(ConstructFamily::Node, "statement")
}
