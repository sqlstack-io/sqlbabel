//! `analyze`: parse SQLite, then convert its one statement or refuse.

use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::refuse_unparsed::refuse_unparsed;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::sqlite::parse::main::parse::parse;
use sqlbabel_syntax::tokens::errors::ParseFailure;
use sqlbabel_syntax::tokens::models::SourceLines;

use crate::sqlite::conversion::main::_convert_statement::convert_statement;
use crate::sqlite::conversion::models::Converted;

/// The DuckDB conversion of `sql`, which must be one SQLite statement the parser reads whole and name no parameter.
pub fn analyze(sql: &str) -> Result<Converted, Refusal> {
    analyze_bound(sql, &[])
}

/// The DuckDB conversion of `sql`, which must be one SQLite statement the parser reads whole, each parameter marker it names bound in `bindings` to a literal, by its name or as `?N`; the literal's storage class is the parameter's.
pub fn analyze_bound(sql: &str, bindings: &[(String, String)]) -> Result<Converted, Refusal> {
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
    match parsed.statements.as_slice() {
        [statement] => convert_statement(statement, sql, bindings),
        statements => Err(missing(
            statement_construct(),
            format!("a conversion reads one statement, not {}", statements.len()),
        )),
    }
}

fn statement_construct() -> Construct {
    Construct::new(ConstructFamily::Node, "statement")
}
