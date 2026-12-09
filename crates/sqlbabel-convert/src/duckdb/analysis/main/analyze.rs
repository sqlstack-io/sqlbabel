//! `analyze`: parse DuckDB SQL, then convert its one statement to BigQuery or refuse.

use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::refuse_unparsed::refuse_unparsed;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::duckdb::parse;
use sqlbabel_syntax::tokens::errors::ParseFailure;
use sqlbabel_syntax::tokens::models::SourceLines;

use crate::duckdb::conversion::main::_convert_statement::convert_statement;
use crate::duckdb::conversion::models::{Converted, DuckdbOptions};

/// The BigQuery conversion of `sql`, which must be one DuckDB statement the parser reads whole.
pub fn analyze(sql: &str) -> Result<Converted, Refusal> {
    analyze_with(sql, DuckdbOptions::default())
}

/// As [`analyze`], relying on what `options` allows.
pub fn analyze_with(sql: &str, options: DuckdbOptions) -> Result<Converted, Refusal> {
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
        [statement] => convert_statement(statement, options),
        statements => Err(missing(
            statement_construct(),
            format!("a conversion reads one statement, not {}", statements.len()),
        )),
    }
}

fn statement_construct() -> Construct {
    Construct::new(ConstructFamily::Node, "statement")
}
