//! `duckdb_builtin_function`: whether DuckDB has a built-in function called `name`.

use crate::duckdb::profile::_helpers::functions::duckdb_function;

/// Whether DuckDB has a built-in function, macro or special form called `name`, compared as DuckDB compares function names, without case; a macro of that name would take its calls.
pub fn duckdb_builtin_function(name: &str) -> bool {
    duckdb_function(name)
}
