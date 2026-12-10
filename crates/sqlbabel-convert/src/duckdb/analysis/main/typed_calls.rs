//! `typed_calls`: the calls a DuckDB statement makes, typed as conversion reads them.

use sqlbabel_parse::duckdb::parse;

use crate::analysis::main::whole_statement::whole_statement;
use crate::duckdb::conversion::main::_statement_calls::statement_calls;

/// Each call of the one statement `sql` whose arguments conversion types, by upper-case name and the arguments' type families as `DuckdbType::family` names them, whether or not the statement converts; empty when `sql` is not one statement the parser reads whole.
pub fn typed_calls(sql: &str) -> Vec<(String, Vec<String>)> {
    whole_statement(parse(sql)).map_or_else(Vec::new, |statement| statement_calls(&statement))
}
