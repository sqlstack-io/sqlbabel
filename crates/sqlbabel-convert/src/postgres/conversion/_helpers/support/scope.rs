//! What an expression can see: the columns of the relation it reads, and whether it may aggregate.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::postgres::conversion::models::{Emitted, PostgresType};

/// A relation's columns: the name as defined, and the PostgreSQL type.
pub(crate) type Columns = Vec<(String, PostgresType)>;

/// The relation a query block reads.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scope {
    /// The name the block calls the relation by.
    pub(crate) relation: Option<String>,
    /// Its columns, in order.
    pub(crate) columns: Columns,
    /// The block's own output names and expressions, which `ORDER BY` may name.
    pub(crate) outputs: Vec<(String, Emitted)>,
    /// The `GROUP BY` columns of a block that aggregates, by name; `None` for a block that does not.
    pub(crate) groups: Option<Vec<String>>,
    /// The block's named windows, `WINDOW name AS (...)`, as the tree holds their definitions.
    pub(crate) windows: Vec<(String, serde_json::Value)>,
    /// The relations the statement defines, by name, which a subquery of the block may read.
    pub(crate) tables: Vec<(String, Columns)>,
    /// The `FROM` clause as DuckDB SQL, without the keyword; `None` without one.
    pub(crate) from: Option<String>,
    /// For a block reading joined relations, each relation by the name that qualifies its columns; empty otherwise, `relation` then naming the one relation.
    pub(crate) joined: Vec<(String, Columns)>,
    /// For a block reading joined relations, the joined row's columns in `*` order with their DuckDB SQL: each merged `USING` column once, then the others.
    pub(crate) row: Vec<(String, Emitted)>,
}

impl Scope {
    /// The relation's one column called `name`, compared exactly, as PostgreSQL compares folded names.
    pub(crate) fn column(&self, name: &str) -> Option<&(String, PostgresType)> {
        let mut found = self.columns.iter().filter(|(column, _)| *column == name);
        match (found.next(), found.next()) {
            (Some(column), None) => Some(column),
            _ => None,
        }
    }

    /// The column `name` of the joined relation `qualifier`, compared exactly.
    pub(crate) fn qualified(
        &self,
        qualifier: &str,
        name: &str,
    ) -> Option<Option<&(String, PostgresType)>> {
        let (_, columns) = self
            .joined
            .iter()
            .find(|(relation, _)| relation == qualifier)?;
        let mut found = columns.iter().filter(|(column, _)| *column == name);
        Some(match (found.next(), found.next()) {
            (Some(column), None) => Some(column),
            _ => None,
        })
    }

    /// Whether more than one of the columns the block reads is called `name`, which PostgreSQL rejects as ambiguous.
    pub(crate) fn ambiguous(&self, name: &str) -> bool {
        self.columns
            .iter()
            .filter(|(column, _)| *column == name)
            .nth(1)
            .is_some()
    }

    /// The block's one output called `name`, compared exactly.
    pub(crate) fn output(&self, name: &str) -> Option<&(String, Emitted)> {
        let mut found = self.outputs.iter().filter(|(output, _)| *output == name);
        match (found.next(), found.next()) {
            (Some(output), None) => Some(output),
            _ => None,
        }
    }
}

/// Where an expression is converted.
#[derive(Clone, Copy)]
pub(crate) struct Site<'a> {
    /// The record of rules applied.
    pub(crate) log: &'a ProvenanceLog,
    /// The relation the expression reads.
    pub(crate) scope: &'a Scope,
    /// Whether a bare name may be one of the block's output names, as in `ORDER BY`.
    pub(crate) outputs: bool,
    /// Whether aggregate and window calls may appear, and columns must be grouped in a block that aggregates: the select list, `HAVING` and `ORDER BY`, not their calls' arguments, `WHERE` or `GROUP BY`.
    pub(crate) aggregates: bool,
    /// Whether window calls may appear: the select list and `ORDER BY`, not `HAVING` or a window call's own parts.
    pub(crate) windows: bool,
    /// Whether the expression is a `WHERE` or `HAVING` condition, whose subqueries PostgreSQL may evaluate once before reading any row.
    pub(crate) filter: bool,
}
