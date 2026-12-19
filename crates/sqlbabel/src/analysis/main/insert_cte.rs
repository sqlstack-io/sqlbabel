//! Identify an INSERT with RETURNING in a DuckDB common table expression.

use sqlbabel_syntax::Expression;

/// Whether a CTE of this query returns the rows of an INSERT.
pub(crate) fn insert_cte(statement: &Expression) -> bool {
    let Expression::Select(select) = statement else {
        return false;
    };
    select.with.as_ref().is_some_and(|with| {
        with.ctes.iter().any(|cte| {
            matches!(&cte.this, Expression::Insert(insert) if !insert.returning.is_empty())
        })
    })
}
