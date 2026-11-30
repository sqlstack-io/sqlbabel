//! The one SQLite statement a conversion reads.

use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::refuse_unparsed::refuse_unparsed;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::sqlite::parse::main::parse::parse;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::tokens::errors::ParseFailure;
use sqlbabel_syntax::tokens::models::SourceLines;

/// The one statement `sql` holds, read whole by the parser; refused otherwise.
pub(crate) fn one_statement(sql: &str) -> Result<Expression, Refusal> {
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
            statement_construct(),
            "the parser kept part of the statement outside the tree".to_owned(),
        ));
    }
    let count = parsed.statements.len();
    let mut statements = parsed.statements.into_iter();
    match (statements.next(), statements.next()) {
        (Some(statement), None) => Ok(statement),
        _ => Err(missing(
            statement_construct(),
            format!("a conversion reads one statement, not {count}"),
        )),
    }
}

fn statement_construct() -> Construct {
    Construct::new(ConstructFamily::Node, "statement")
}
