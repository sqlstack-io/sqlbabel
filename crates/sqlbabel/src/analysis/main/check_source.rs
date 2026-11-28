//! `check_source`: what is wrong with some Snowflake SQL before any schema or conversion.

use sqlbabel_diagnostics::diagnostics::main::diagnose::diagnose;
use sqlbabel_diagnostics::diagnostics::models::Diagnostic;
use sqlbabel_diagnostics::refusals::main::refuse_unparsed::refuse_unparsed;
use sqlbabel_diagnostics::snowflake::refusals::main::snowflake_rejections::snowflake_rejections;
use sqlbabel_parse::parsing::main::parse_source_within::parse_source_within;
use sqlbabel_syntax::Dialect;
use sqlbabel_syntax::tokens::models::SourceLines;

/// The parse failure, or every construct Snowflake rejects, calls nesting `max_call_depth` deep.
pub fn check_source(sql: &str, max_call_depth: Option<usize>) -> Result<Vec<Diagnostic>, String> {
    let lines = SourceLines::new(sql);
    let refusals = match parse_source_within(sql, Dialect::Snowflake, max_call_depth) {
        Ok(statements) if statements.is_empty() => {
            return Err("the input holds no SQL statement".to_owned());
        }
        Ok(statements) => statements
            .iter()
            .flat_map(|statement| snowflake_rejections(statement, (sql, &lines)))
            .collect(),
        Err(failure) => vec![refuse_unparsed(&failure, &lines)],
    };
    Ok(diagnose(&refusals, sql))
}
