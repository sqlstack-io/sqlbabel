//! What an expression can see: the columns of the relation it reads and the aliases defined before it.

use std::cell::RefCell;

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::clickhouse::conversion::models::{ClickHouseType, Emitted};

/// A column of a relation: its name, its type and whether that type is `Nullable`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Column {
    /// The name as defined.
    pub(crate) name: String,
    /// The ClickHouse type.
    pub(crate) data_type: ClickHouseType,
    /// Whether the type is `Nullable`.
    pub(crate) nullable: bool,
    /// The least and greatest of its non-NULL values truncated toward zero, when every one is a finite number.
    pub(crate) bounds: Option<(i128, i128)>,
    /// Every non-NULL integer before filtering, for proofs that need more than extrema.
    pub(crate) integers: Vec<i128>,
    /// Every String cell in source order, including NULL, before filtering.
    pub(crate) texts: Vec<Option<String>>,
    /// Longest unpadded text value in the input.
    pub(crate) max_bytes: usize,
}

/// The relation a query block reads.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scope {
    /// The name the block calls the relation by.
    pub(crate) relation: Option<String>,
    /// Upper bound on contributing rows before filtering.
    pub(crate) rows: usize,
    /// Its columns, in order.
    pub(crate) columns: Vec<Column>,
    /// The aliases the select list defines, each with what it stands for; ClickHouse reads them anywhere in the block.
    pub(crate) aliases: Vec<(String, Emitted)>,
    /// The error ClickHouse raises when it analyses the block, before it reads a row, when a rule found one.
    pub(crate) rejection: RefCell<Option<&'static str>>,
}

impl Scope {
    /// The relation's one column called `name`, compared exactly, as ClickHouse compares names.
    pub(crate) fn column(&self, name: &str) -> Option<&Column> {
        let mut found = self.columns.iter().filter(|column| column.name == name);
        match (found.next(), found.next()) {
            (Some(column), None) => Some(column),
            _ => None,
        }
    }

    /// Records that ClickHouse rejects the block with `message` when it analyses it, whatever its rows.
    pub(crate) fn reject(&self, message: &'static str) {
        self.rejection.borrow_mut().get_or_insert(message);
    }

    /// What the alias `name` stands for, compared exactly.
    pub(crate) fn alias(&self, name: &str) -> Option<&Emitted> {
        self.aliases
            .iter()
            .find(|(alias, _)| alias == name)
            .map(|(_, emitted)| emitted)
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
