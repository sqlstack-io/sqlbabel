//! The warehouses, and the parts a writer's recipe is made of.

use crate::operations::models::{Operation, PowerRules};
use crate::writing::types::{BothSides, Hold};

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

/// A warehouse's SQL for each operation. All are function pointers, which cannot carry a value from run time into the SQL.
#[derive(Clone, Copy, Debug)]
pub struct Recipes {
    /// The SQL for an operation, or `None` when it is not written yet.
    pub operation: fn(Operation) -> Option<Vec<Piece>>,
    /// Used when one operand can fail and the other could hide it. `None` for a warehouse that never hides one.
    pub both_sides: Option<BothSides>,
    /// Works each operand out once, for a recipe that uses a calculation more than once. `None` for a warehouse that cannot.
    pub hold: Option<Hold>,
}

/// A warehouse's own words for a power. In each, `#` is the base and `@` the exponent.
#[derive(Clone, Copy, Debug)]
pub struct PowerWords {
    /// What its function does by itself.
    pub own: PowerRules,
    /// Its function.
    pub power: &'static str,
    /// The same, of the base without its sign.
    pub power_of_size: &'static str,
    /// Whether the exponent is NaN.
    pub is_nan: &'static str,
    /// Whether the exponent is a finite number that is not whole.
    pub is_fraction: &'static str,
    /// NaN.
    pub nan: &'static str,
    /// Infinity.
    pub infinity: &'static str,
    /// Minus infinity.
    pub minus_infinity: &'static str,
    /// What 0 gives to a power below zero, an infinity with the right sign. `None` where the function gives it by itself.
    pub signed_infinity: Option<&'static str>,
    /// The text before and after a condition under which 0 to a power below zero fails.
    pub zero_fails: (&'static str, &'static str),
    /// The same for a number below zero to a power it does not have.
    pub negative_fails: (&'static str, &'static str),
}

/// One part of a recipe. SQL text is fixed when the writer is compiled, and an operand is only its position, so a recipe never sees a query's names, values or SQL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    /// SQL text.
    Sql(&'static str),
    /// A name the recipe gives an operand. It gets a number where an operand's SQL already has that name.
    Name(&'static str),
    /// A number worked out from the operation's types, such as a precision or a power of ten.
    Number(u128),
    /// The operand at this position, from 0.
    Operand(usize),
}
