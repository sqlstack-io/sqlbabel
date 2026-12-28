//! `resolved_relation_name`: the spelling of one stored relation name part.

use crate::naming::main::resolved_column_name::resolved_column_name;
use sqlbabel_syntax::Dialect;

/// Default stored spelling of one valid decoded table name part (Unity Catalog on Databricks), excluding aliases.
pub fn resolved_relation_name(name: &str, quoted: bool, dialect: Dialect) -> String {
    match dialect {
        Dialect::Databricks => name.to_lowercase(),
        _ => resolved_column_name(name, quoted, dialect),
    }
}
