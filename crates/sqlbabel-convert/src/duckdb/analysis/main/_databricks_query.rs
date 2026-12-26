//! Convert a self-contained DuckDB query to Databricks SQL.

use sqlbabel_blocks::checking::constants::LOAD_H3;
use sqlbabel_blocks::macros::constants::{
    DECIMAL_QUOTIENT_V2, JSON_CHECKED_V7, JSON_EXPONENT_V1, VARIANT_FLOAT_V1, VARIANT_FLOAT_V2,
    VARIANT_JSON_TEXT_V2, VARIANT_TEXT_V2,
};
use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_tokenize::lossless::main::tokenize_lossless::tokenize_lossless;
use sqlbabel_tokenize::{TokenKind, TokenizerConfig};

use crate::duckdb::analysis::_helpers::analyze_with::analyze_with;
use crate::duckdb::conversion::main::_convert_databricks::convert_databricks;
use crate::duckdb::conversion::models::Converted;

/// Convert `sql` for Databricks, lowering step calls only when `steps` says a reader's site table placed them.
pub(super) fn databricks_query(
    sql: &str,
    (tables, steps): (Option<&serde_json::Map<String, serde_json::Value>>, bool),
) -> Result<Converted, Refusal> {
    let sql = sql
        .trim_start()
        .strip_prefix(LOAD_H3)
        .and_then(|rest| rest.trim_start().strip_prefix(';'))
        .unwrap_or(sql);
    let (query, helper) =
        helper_program(sql).map_or((sql, None), |(query, helper)| (query, Some(helper)));
    analyze_with(query, |statement| {
        convert_databricks(statement, tables, (helper, steps))
    })
}

/// Check the helper chain; each definition ends at the first `;` after a prefix matching it.
fn helper_program(sql: &str) -> Option<(&str, &'static str)> {
    if !sql.trim_start().starts_with("CREATE SCHEMA") {
        return None;
    }
    let (schema, mut rest) = sql.split_once(';')?;
    let helper = if sql.contains(DECIMAL_QUOTIENT_V2) {
        DECIMAL_QUOTIENT_V2
    } else if sql.contains(JSON_EXPONENT_V1) {
        JSON_EXPONENT_V1
    } else if sql.contains(VARIANT_FLOAT_V2) && sql.contains(JSON_CHECKED_V7) {
        VARIANT_FLOAT_V2
    } else if sql.contains(VARIANT_FLOAT_V1) && sql.contains(JSON_CHECKED_V7) {
        VARIANT_FLOAT_V1
    } else if sql.contains(VARIANT_TEXT_V2) {
        VARIANT_TEXT_V2
    } else if sql.contains(VARIANT_JSON_TEXT_V2) {
        VARIANT_JSON_TEXT_V2
    } else {
        JSON_CHECKED_V7
    };
    let mut calls = format!("sqlbabel.{helper}(");
    if helper == VARIANT_TEXT_V2 && sql.to_ascii_lowercase().contains(VARIANT_JSON_TEXT_V2) {
        calls.push_str(&format!("sqlbabel.{VARIANT_JSON_TEXT_V2}("));
    } else if matches!(
        helper,
        JSON_EXPONENT_V1 | VARIANT_FLOAT_V1 | VARIANT_FLOAT_V2
    ) || (matches!(helper, VARIANT_JSON_TEXT_V2 | VARIANT_TEXT_V2)
        && sql.contains(JSON_CHECKED_V7))
    {
        calls.push_str(&format!("sqlbabel.{JSON_CHECKED_V7}("));
    }
    let expected = helper_statements(&[&calls]);
    let (create, helpers) = expected.split_first()?;
    if schema.trim() != create || helpers.is_empty() {
        return None;
    }
    for registered in helpers {
        let end = rest
            .match_indices(';')
            .map(|(at, _)| at)
            .find(|&at| matches_definition(&rest[..at], registered))?;
        rest = &rest[end + 1..];
    }
    Some((rest, helper))
}

fn matches_definition(definition: &str, helper: &str) -> bool {
    if definition.trim() == helper {
        return true;
    }
    let tokens = |text: &str| tokenize_lossless(text, TokenizerConfig::default());
    let (Ok(actual), Ok(registered)) = (tokens(definition), tokens(helper)) else {
        return false;
    };
    let significant =
        |token: &&sqlbabel_tokenize::LosslessToken| token.kind != TokenKind::Whitespace;
    actual
        .iter()
        .filter(significant)
        .map(|t| t.text(definition))
        .eq(registered
            .iter()
            .filter(significant)
            .map(|t| t.text(helper)))
}
