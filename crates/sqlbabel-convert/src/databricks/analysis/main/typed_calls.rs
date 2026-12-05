//! `typed_calls`: the calls a Databricks statement writes, with their arguments as written.

use sqlbabel_parse::databricks::parse::main::parse::parse;

use crate::analysis::main::whole_statement::whole_statement;
use crate::analysis::main::written_calls::written_calls;

/// Each function and aggregate call of the one statement `sql`, nested ones included, by upper-case name and one untyped family per argument as written; empty when `sql` is not one statement the parser reads whole.
pub fn typed_calls(sql: &str) -> Vec<(String, Vec<String>)> {
    whole_statement(parse(sql)).map_or_else(Vec::new, |statement| written_calls(&statement))
}
