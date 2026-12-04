//! `typed_calls`: the calls a PostgreSQL statement makes, typed as conversion reads them.

use sqlbabel_parse::postgres::parse::main::parse::parse;

use crate::postgres::conversion::main::_convert_statement::statement_calls;

/// Each call of the one statement `sql` whose arguments conversion types, by upper-case name and the arguments' type families, whether or not the statement converts; empty when `sql` is not one statement the parser reads whole.
pub fn typed_calls(sql: &str) -> Vec<(String, Vec<String>)> {
    match parse(sql) {
        Ok(parsed) if parsed.gaps.is_empty() => match parsed.statements.as_slice() {
            [statement] => statement_calls(statement),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}
