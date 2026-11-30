//! What an expression can see: the relations its query block reads, and the relations the statement defines.

use std::rc::Rc;

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::sqlite::conversion::_helpers::support::tree::quoted;
use crate::sqlite::conversion::models::Emitted;

/// A relation's columns: the name as defined, and what conversion knows of its values.
pub(crate) type Columns = Vec<(String, Emitted)>;

/// A relation a `WITH` clause defines: its name, its columns and, when known, its rows.
#[derive(Clone, Debug)]
pub(crate) struct Relation {
    pub(crate) name: String,
    pub(crate) columns: Columns,
    pub(crate) rows: Option<usize>,
    /// Whether its rows are literal ones, which DuckDB scans in the order SQLite does.
    pub(crate) literal: bool,
}

/// A relation the block reads: the name the block calls it by, when it has one, its columns, and the columns of it a `USING` or `NATURAL` join leaves out of `*`.
#[derive(Clone, Debug)]
pub(crate) struct Read {
    pub(crate) name: Option<String>,
    pub(crate) columns: Columns,
    pub(crate) hidden: Vec<String>,
}

impl Read {
    /// Whether the relation has a column called `name`, compared without regard to ASCII case.
    pub(crate) fn has(&self, name: &str) -> bool {
        self.columns
            .iter()
            .any(|(column, _)| column.eq_ignore_ascii_case(name))
    }

    /// Whether a `USING` or `NATURAL` join leaves the column `name` of the relation out of `*` and unqualified names.
    pub(crate) fn hides(&self, name: &str) -> bool {
        self.hidden
            .iter()
            .any(|hidden| hidden.eq_ignore_ascii_case(name))
    }
}

/// The relations a query block reads, and what an expression in it can see.
#[derive(Clone, Debug)]
pub(crate) struct Scope {
    /// The relations of its `FROM`, in order.
    pub(crate) reads: Vec<Read>,
    /// Column names a `USING` or `NATURAL` join merges, each with the read whose column an unqualified name reads.
    pub(crate) merged: Vec<(String, usize)>,
    /// The rows the block reads, when known: one without a `FROM`.
    pub(crate) rows: Option<usize>,
    /// Whether the block reads one relation of literal rows, which DuckDB scans in the order SQLite does.
    pub(crate) literal: bool,
    /// Whether a `WHERE` or `FILTER` may drop rows, so the columns' known values are a superset of an aggregate's input, in no known order.
    pub(crate) filtered: bool,
    /// The relations the statement defines that the block may name.
    pub(crate) relations: Rc<Vec<Relation>>,
    /// The statement's SQLite text, which names unaliased result columns.
    pub(crate) source: Rc<str>,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            reads: Vec::new(),
            merged: Vec::new(),
            rows: Some(1),
            literal: false,
            filtered: false,
            relations: Rc::default(),
            source: Rc::from(""),
        }
    }
}

impl Scope {
    /// The one column called `name` among the relations read, compared without regard to ASCII case, as SQLite compares names; a merged join column reads its left relation's.
    pub(crate) fn column(&self, name: &str) -> Option<(String, Emitted)> {
        if let Some((_, read)) = self
            .merged
            .iter()
            .find(|(merged, _)| merged.eq_ignore_ascii_case(name))
        {
            let visible = self
                .reads
                .iter()
                .filter(|read| read.has(name) && !read.hides(name))
                .count();
            return match visible {
                1 => self.read_column(*read, name),
                _ => None,
            };
        }
        let mut found = self
            .reads
            .iter()
            .enumerate()
            .filter(|(_, read)| read.has(name));
        match (found.next(), found.next()) {
            (Some((index, _)), None) => self.read_column(index, name),
            _ => None,
        }
    }

    /// The column `name` of the relation the block calls `table`.
    pub(crate) fn qualified(&self, table: &str, name: &str) -> Option<(String, Emitted)> {
        let mut found = self.reads.iter().enumerate().filter(|(_, read)| {
            read.name
                .as_deref()
                .is_some_and(|read| read.eq_ignore_ascii_case(table))
        });
        match (found.next(), found.next()) {
            (Some((index, _)), None) => self.read_column(index, name),
            _ => None,
        }
    }

    /// The columns `*` selects, or with `table` those of that relation: each named as defined, `*` leaving out the columns a join merges into its left relation's.
    pub(crate) fn starred(&self, table: Option<&str>) -> Option<Columns> {
        let mut columns: Columns = Vec::new();
        for (index, read) in self.reads.iter().enumerate() {
            let named = read
                .name
                .as_deref()
                .is_some_and(|name| table.is_some_and(|table| name.eq_ignore_ascii_case(table)));
            if table.is_some() && !named {
                continue;
            }
            for (column, _) in &read.columns {
                if table.is_none()
                    && read
                        .hidden
                        .iter()
                        .any(|hidden| hidden.eq_ignore_ascii_case(column))
                {
                    continue;
                }
                columns.push(self.read_column(index, column)?);
            }
        }
        match columns.is_empty() {
            true => None,
            false => Some(columns),
        }
    }

    /// Column `name` of read `index`, its SQL qualified by the read's name when the block reads several relations.
    pub(crate) fn read_column(&self, index: usize, name: &str) -> Option<(String, Emitted)> {
        let read = self.reads.get(index)?;
        let mut found = read
            .columns
            .iter()
            .filter(|(column, _)| column.eq_ignore_ascii_case(name));
        let (defined, emitted) = match (found.next(), found.next()) {
            (Some(column), None) => column,
            _ => return None,
        };
        let sql = match (self.reads.len(), &read.name) {
            (1, _) => quoted(defined),
            (_, Some(relation)) => format!("{}.{}", quoted(relation), quoted(defined)),
            (_, None) => return None,
        };
        Some((
            defined.clone(),
            Emitted {
                sql,
                ..emitted.clone()
            },
        ))
    }
}

/// Where an expression is converted.
#[derive(Clone, Copy)]
pub(crate) struct Site<'a> {
    /// The record of rules applied.
    pub(crate) log: &'a ProvenanceLog,
    /// The relations the expression reads.
    pub(crate) scope: &'a Scope,
}
