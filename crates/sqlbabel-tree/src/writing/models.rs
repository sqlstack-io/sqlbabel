//! The warehouses, and the parts a writer's recipe is made of.

use crate::operations::models::Operation;
use crate::writing::types::BothSides;

/// The warehouses SQL is written for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warehouse {
    /// Snowflake.
    Snowflake,
    /// Databricks.
    Databricks,
    /// BigQuery.
    BigQuery,
    /// PostgreSQL.
    Postgres,
    /// ClickHouse.
    ClickHouse,
    /// DuckDB.
    DuckDb,
}

/// A warehouse's SQL for each operation. Both are function pointers, which cannot carry a value from run time into the SQL.
#[derive(Clone, Copy, Debug)]
pub struct Recipes {
    /// The SQL for an operation, or `None` when it is not written yet.
    pub operation: fn(Operation) -> Option<Vec<Piece>>,
    /// Used when one operand can divide by zero and the other could hide it. `None` for a warehouse that never hides one.
    pub both_sides: Option<BothSides>,
}

/// One part of a recipe. SQL text is fixed when the writer is compiled, and an operand is only its position, so a recipe never sees a query's names, values or SQL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    /// SQL text.
    Sql(&'static str),
    /// A number worked out from the operation's types, such as a precision or a power of ten.
    Number(u128),
    /// The operand at this position, from 0.
    Operand(usize),
}
