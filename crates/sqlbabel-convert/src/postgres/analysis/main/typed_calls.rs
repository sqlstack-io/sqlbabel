//! `typed_calls`: the calls a PostgreSQL statement makes, typed as conversion reads them.

use sqlbabel_parse::postgres::parse::main::parse::parse;

use crate::analysis::main::whole_statement::whole_statement;
use crate::postgres::conversion::main::_statement_calls::statement_calls;

/// Each call of the one statement `sql` whose arguments conversion types, by upper-case name and the arguments' type families, whether or not the statement converts; empty when `sql` is not one statement the parser reads whole.
pub fn typed_calls(sql: &str) -> Vec<(String, Vec<String>)> {
    whole_statement(parse(sql)).map_or_else(Vec::new, |statement| statement_calls(&statement))
}
