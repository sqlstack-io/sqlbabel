//! `postgres_builtin_function`: whether PostgreSQL's catalogue holds a function called `name`.

use crate::postgres::profile::_helpers::typing::builtin_function;

/// Whether `pg_catalog` holds a function, aggregate or window function called `name`, compared exactly, as PostgreSQL compares folded names; a call of that name reaches it before any schema on the search path.
pub fn postgres_builtin_function(name: &str) -> bool {
    builtin_function(name)
}
