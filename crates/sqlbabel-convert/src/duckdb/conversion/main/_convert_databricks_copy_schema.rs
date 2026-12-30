//! Bind a schema copy to the complete setup inventory.

use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::databricks::copy_schema::copy_schema;
use crate::duckdb::conversion::_helpers::databricks::effects::{tree, unsupported};
use crate::duckdb::conversion::models::ConvertedEffect;

pub(in crate::duckdb) fn convert_databricks_copy_schema(
    (setup, statements): (&[Expression], &[Expression]),
    probe: &str,
) -> Result<ConvertedEffect, Refusal> {
    let ([create, seed, attach], [copy]) = (setup, statements) else {
        return Err(unsupported("the entire database must be one seeded table"));
    };
    copy_schema(
        (&tree(create)?["create_table"], &tree(seed)?["insert"]),
        (&tree(attach)?["attach"], &tree(copy)?["copy"]),
        probe,
    )
}
