//! The warehouses, and the parts a writer's recipe is made of.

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
