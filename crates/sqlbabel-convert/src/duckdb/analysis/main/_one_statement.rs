//! Parse a single complete DuckDB effect statement.

use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::refuse_unparsed::refuse_unparsed;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::duckdb::parse;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::tokens::errors::ParseFailure;
use sqlbabel_syntax::tokens::models::SourceLines;
/// The one statement `sql` holds, read whole by the parser.
pub(super) fn one_statement(sql: &str) -> Result<Expression, Refusal> {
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
