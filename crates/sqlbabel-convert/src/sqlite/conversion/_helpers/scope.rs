//! What an expression can see: the columns of the relation it reads.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::sqlite::conversion::models::Emitted;

/// A relation's columns: the name as defined, and what conversion knows of its values.
pub(crate) type Columns = Vec<(String, Emitted)>;

/// The relation a query block reads.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scope {
    /// The name the block calls the relation by.
    pub(crate) relation: Option<String>,
    /// Its columns, in order, each column's SQL its quoted name.
    pub(crate) columns: Columns,
}

impl Scope {
    /// The relation's one column called `name`, compared without regard to ASCII case, as SQLite compares names.
    pub(crate) fn column(&self, name: &str) -> Option<&(String, Emitted)> {
        let mut found = self
            .columns
            .iter()
            .filter(|(column, _)| column.eq_ignore_ascii_case(name));
        match (found.next(), found.next()) {
            (Some(column), None) => Some(column),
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
}
