//! What an expression can see: the columns of the relation it reads, and whether it may aggregate.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::postgres::conversion::_helpers::support::tree::quoted;
use crate::postgres::conversion::constants::MERGED_KEY;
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
    /// For a block reading joined relations, the names of its merged `USING` columns, which only a bare name reads.
    pub(crate) merged: Vec<String>,
    /// Each `USING` join's own alias, `a JOIN b USING (k) AS j`, with the merged columns it offers and nothing else.
    pub(crate) join_aliases: Vec<(String, Vec<(String, Emitted)>)>,
    /// Whether the block is the statement's own, with no enclosing query whose columns a name could read.
    pub(crate) top: bool,
    /// Whether an outer join of the block may null-extend a relation, whose whole row PostgreSQL then reads as NULL.
    pub(crate) outer: bool,
    /// The operands a list already holds, by the name that reads each, for the one operation on them.
    pub(crate) held: Vec<(String, Emitted)>,
    /// The SQL functions the script created, which a call may name; empty where none may be called.
    pub(crate) routines: Vec<Routine>,
}

/// A polymorphic pseudo-type of a SQL function's parameter or result, which each call resolves from its arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pseudo {
    /// `anyelement`: one type all such arguments share.
    Element,
    /// `anyarray`: an array of that type.
    Array,
    /// `anynonarray`: that type, which may be no array.
    NonArray,
    /// `anyenum`: that type, which must be an enum.
    Enum,
    /// `anyrange`: a range of that type.
    Range,
    /// `anymultirange`: a multirange of that type.
    Multirange,
    /// `anycompatible`: the common type its arguments are cast to.
    Compatible,
    /// `anycompatiblearray`: an array of that common type.
    CompatibleArray,
    /// `anycompatiblenonarray`: that common type, which may be no array.
    CompatibleNonArray,
    /// `anycompatiblerange`: a range of that common type.
    CompatibleRange,
    /// `anycompatiblemultirange`: a multirange of that common type.
    CompatibleMultirange,
}

impl Pseudo {
    /// Whether the pseudo-type is a range or multirange one, which only a range or multirange argument resolves.
    pub(crate) fn ranged(self) -> bool {
        matches!(
            self,
            Self::Range | Self::Multirange | Self::CompatibleRange | Self::CompatibleMultirange
        )
    }

    /// Whether the pseudo-type is of the `anycompatible` family, resolved apart from the `anyelement` family.
    pub(crate) fn compatible(self) -> bool {
        matches!(
            self,
            Self::Compatible
                | Self::CompatibleArray
                | Self::CompatibleNonArray
                | Self::CompatibleRange
                | Self::CompatibleMultirange
        )
    }
}

/// A polymorphic SQL function: its body, which each call converts with the types its arguments resolve, and each parameter's and the result's pseudo-type, `None` for a declared type.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Generic {
    /// The one expression the body returns, as the tree holds it.
    pub(crate) body: serde_json::Value,
    /// Each parameter's pseudo-type, in order.
    pub(crate) parameters: Vec<Option<Pseudo>>,
    /// The result's pseudo-type.
    pub(crate) returns: Option<Pseudo>,
}

/// A SQL function the script created, as a DuckDB macro of the same name holds it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Routine {
    /// The name as PostgreSQL folds it, in `public`.
    pub(crate) name: String,
    /// Each parameter's name and type, in order.
    pub(crate) parameters: Vec<(String, PostgresType)>,
    /// The declared result type.
    pub(crate) returns: PostgresType,
    /// The body's result as DuckDB SQL, cast to `returns`.
    pub(crate) result: String,
    /// Whether a NULL argument returns NULL without evaluating the body, as `STRICT` declares.
    pub(crate) strict: bool,
    /// For each parameter, whether the body reads it on every evaluation, outside any branch, short circuit or subquery that DuckDB may leave unevaluated.
    pub(crate) evaluated: Vec<bool>,
    /// For a polymorphic function, its body and pseudo-types: each call is converted inline, so no macro holds it; `None` for a function of declared types.
    pub(crate) generic: Option<Generic>,
    /// For a function returning `record`, each column its body selects, as DuckDB SQL with its type: a table macro holds them, read only in `FROM` with a column definition list; `None` for any other function.
    pub(crate) record: Option<Vec<Emitted>>,
}

impl Routine {
    /// Whether every call evaluates the argument for parameter `index`: under `STRICT` only the first, whose `IS NULL` test always runs, else each the body reads outside any branch.
    pub(crate) fn evaluates(&self, index: usize) -> bool {
        match self.strict {
            true => index == 0,
            false => self.evaluated.get(index) == Some(&true),
        }
    }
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

    /// The merged columns a `USING` join's alias `qualifier` offers, `None` when no join has that alias.
    pub(crate) fn join_alias(&self, qualifier: &str) -> Option<&[(String, Emitted)]> {
        self.join_aliases
            .iter()
            .find(|(alias, _)| alias == qualifier)
            .map(|(_, columns)| columns.as_slice())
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

    /// Which column of a joined block `qualifier.name` or a bare `name` reads, as `GROUP BY` compares them: a merged column by its name, a join alias's column as the merged column while it holds the same value, any other by its DuckDB SQL; `None` when it reads none or several.
    pub(crate) fn identity(&self, qualifier: Option<&str>, name: &str) -> Option<String> {
        if let Some(columns) = qualifier.and_then(|qualifier| self.join_alias(qualifier)) {
            let (_, aliased) = columns.iter().find(|(column, _)| column == name)?;
            let current = self.row.iter().find(|(column, _)| column == name);
            return Some(
                match current.is_some_and(|(_, merged)| merged.sql == aliased.sql) {
                    true => format!("{MERGED_KEY}{name}"),
                    false => aliased.sql.clone(),
                },
            );
        }
        match qualifier {
            Some(qualifier) => self
                .qualified(qualifier, name)
                .flatten()
                .map(|(written, _)| format!("{}.{}", quoted(qualifier), quoted(written))),
            None if self.ambiguous(name) => None,
            None if self.merged.iter().any(|merged| merged == name) => {
                Some(format!("{MERGED_KEY}{name}"))
            }
            None => self
                .row
                .iter()
                .find(|(column, _)| column == name)
                .map(|(_, emitted)| emitted.sql.clone()),
        }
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
