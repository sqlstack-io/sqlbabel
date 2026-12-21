//! Convert a self-contained DuckDB query to Databricks SQL.

use sqlbabel_blocks::macros::constants::DECIMAL_QUOTIENT_V2;
use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_tokenize::lossless::main::tokenize_lossless::tokenize_lossless;
use sqlbabel_tokenize::{TokenKind, TokenizerConfig};

use crate::duckdb::analysis::main::_analyze_with::analyze_with;
use crate::duckdb::conversion::main::_convert_databricks::convert_databricks;
use crate::duckdb::conversion::models::Converted;

pub(super) fn databricks_query(
    sql: &str,
    tables: Option<&serde_json::Map<String, serde_json::Value>>,
) -> Result<Converted, Refusal> {
    let query = quotient_program(sql);
    analyze_with(query.unwrap_or(sql), |statement| {
        convert_databricks(statement, tables, query.is_some())
    })
}

/// Match both registered definitions in order, allowing layout whitespace only between tokens.
fn quotient_program(sql: &str) -> Option<&str> {
    if !sql.trim_start().starts_with("CREATE SCHEMA") || !sql.contains(DECIMAL_QUOTIENT_V2) {
        return None;
    }
    let (schema, rest) = sql.split_once(';')?;
    let (definition, query) = rest.split_once(';')?;
    let expected = helper_statements(&[&format!("sqlbabel.{DECIMAL_QUOTIENT_V2}(")]);
    let [create, helper] = expected.as_slice() else {
        return None;
    };
    let tokens = |text: &str| tokenize_lossless(text, TokenizerConfig::default());
    let (Ok(actual), Ok(registered)) = (tokens(definition), tokens(helper)) else {
        return None;
    };
    let significant =
        |token: &&sqlbabel_tokenize::LosslessToken| token.kind != TokenKind::Whitespace;
    (schema.trim() == create
        && actual
            .iter()
            .filter(significant)
            .map(|t| t.text(definition))
            .eq(registered
                .iter()
                .filter(significant)
                .map(|t| t.text(helper))))
    .then_some(query)
}
