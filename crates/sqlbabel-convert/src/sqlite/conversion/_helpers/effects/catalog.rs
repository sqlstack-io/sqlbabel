//! What an effect case's earlier statements defined: each table and view with its columns' affinities, storage classes and constraints, and each index.

use std::rc::Rc;

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::support::scope::{self, Columns, Read, Scope};
use crate::sqlite::conversion::_helpers::support::tree::{quoted, refused};
use crate::sqlite::conversion::constants::CONSTRAINT_RULE;
use crate::sqlite::conversion::models::{Collation, Emitted, Literal, StorageClass};

/// A column of a table or view the case defined.
#[derive(Clone, Debug)]
pub(crate) struct Column {
    /// Its name as defined.
    pub(crate) name: String,
    /// The affinity SQLite stores a value by: INTEGER, REAL or TEXT, BLOB for none.
    pub(crate) affinity: StorageClass,
    /// The storage class of every non-NULL value it holds.
    pub(crate) class: StorageClass,
    /// Whether a NOT NULL constraint holds it.
    pub(crate) not_null: bool,
    /// Whether some row may hold NULL in it.
    pub(crate) nulls: bool,
    /// Whether it is a generated column.
    pub(crate) generated: bool,
    /// Its DEFAULT, folded by its affinity; `None` for NULL.
    pub(crate) default: Option<Literal>,
    /// The collating sequence it declares other than BINARY, which conversion applies only where a comparison reads it.
    pub(crate) collation: Option<Collation>,
}

impl Column {
    /// A plain column of `class`, stored by that affinity, which may hold NULL.
    pub(crate) fn of(name: String, affinity: StorageClass, class: StorageClass) -> Self {
        Self {
            name,
            affinity,
            class,
            not_null: false,
            nulls: true,
            generated: false,
            default: None,
            collation: None,
        }
    }

    /// The column as an expression reads it: its class, and its affinity and collating sequence, which a comparison applies.
    pub(crate) fn emitted(&self) -> Emitted {
        Emitted {
            affinity: self.affinity != StorageClass::Blob,
            declared: Some(self.collation.unwrap_or_default()),
            ..Emitted::of(quoted(&self.name), self.class)
        }
    }
}

/// A PRIMARY KEY, a UNIQUE constraint or a unique index: the columns whose values no two rows share.
#[derive(Clone, Debug)]
pub(crate) struct Key {
    pub(crate) columns: Vec<String>,
    pub(crate) primary: bool,
}

impl Key {
    /// Whether the key's columns are `columns`, in any order, compared without regard to ASCII case.
    pub(crate) fn is(&self, columns: &[String]) -> bool {
        self.columns.len() == columns.len()
            && self.columns.iter().all(|column| named_in(columns, column))
    }

    /// Whether the key holds the column `name`.
    pub(crate) fn holds(&self, name: &str) -> bool {
        self.columns
            .iter()
            .any(|column| column.eq_ignore_ascii_case(name))
    }
}

/// A table or view the case defined.
#[derive(Clone, Debug, Default)]
pub(crate) struct Relation {
    /// Its name as written.
    pub(crate) name: String,
    /// Its columns, in order.
    pub(crate) columns: Vec<Column>,
    /// Whether it is a view.
    pub(crate) view: bool,
    /// Whether it lives in the temp schema.
    pub(crate) temporary: bool,
    /// Its PRIMARY KEY and UNIQUE constraints.
    pub(crate) keys: Vec<Key>,
    /// Whether a CHECK constraint holds its rows.
    pub(crate) checked: bool,
    /// Whether its one key skips a conflicting row, as `UNIQUE ON CONFLICT IGNORE` makes it.
    pub(crate) ignoring: bool,
    /// Whether it declares a foreign key, which conversion drops and SQLite's `DROP COLUMN` still checks.
    pub(crate) foreign: bool,
    /// Its DuckDB definition, which `ADD CHECK` and `DROP CONSTRAINT` rebuild it from; `None` for a view, a table a query defined, or one another `ALTER TABLE` changed.
    pub(crate) definition: Option<Definition>,
    /// The relations a view reads, directly or through other views.
    pub(crate) reads: Vec<String>,
}

impl Relation {
    /// The column called `name`, compared without regard to ASCII case.
    pub(crate) fn column(&self, name: &str) -> Option<&Column> {
        self.columns
            .iter()
            .find(|column| column.name.eq_ignore_ascii_case(name))
    }

    /// The columns as a query reads them.
    pub(crate) fn read_columns(&self) -> Columns {
        self.columns
            .iter()
            .map(|column| (column.name.clone(), column.emitted()))
            .collect()
    }

    /// Whether a generated column is among its columns.
    pub(crate) fn generates(&self) -> bool {
        self.columns.iter().any(|column| column.generated)
    }

    /// Whether a column of the relation declares a collating sequence.
    pub(crate) fn collates(&self) -> bool {
        self.columns.iter().any(|column| column.collation.is_some())
    }
}

/// A CHECK constraint of a table: the name `CONSTRAINT` gives it, the column it is declared on, and its condition as DuckDB SQL.
#[derive(Clone, Debug)]
pub(crate) struct Check {
    pub(crate) name: Option<String>,
    pub(crate) column: Option<usize>,
    pub(crate) sql: String,
}

/// A table's definition as DuckDB SQL: its column and key parts, and its CHECKs.
#[derive(Clone, Debug)]
pub(crate) struct Definition {
    pub(crate) parts: Vec<String>,
    pub(crate) checks: Vec<Check>,
}

impl Definition {
    /// The parenthesised body of `CREATE TABLE`: each CHECK after the column declaring it, the table's own after the keys.
    pub(crate) fn body(&self) -> String {
        let mut parts = self.parts.clone();
        for check in &self.checks {
            let written = format!("CHECK ({})", check.sql);
            match check.column.and_then(|index| parts.get_mut(index)) {
                Some(part) => part.push_str(&format!(" {written}")),
                None => parts.push(written),
            }
        }
        format!("({})", parts.join(", "))
    }
}

/// An index the case defined.
#[derive(Clone, Debug)]
pub(crate) struct Index {
    pub(crate) name: String,
    pub(crate) table: String,
    pub(crate) unique: bool,
    pub(crate) columns: Vec<String>,
}

/// The relations and indexes an effect case has defined so far, in order, and those at the start of the open transaction.
#[derive(Clone, Debug, Default)]
pub(crate) struct Catalog {
    pub(crate) relations: Vec<Relation>,
    pub(crate) indexes: Vec<Index>,
    /// The relations and indexes as they were when the open transaction began, `None` outside one.
    pub(crate) before_transaction: Option<(Vec<Relation>, Vec<Index>)>,
    /// Why what is defined is no longer known, when a statement that may have failed changed it.
    pub(crate) unsettled: Option<String>,
}

impl Catalog {
    /// The relation called `name`, compared without regard to ASCII case, as SQLite compares names.
    pub(crate) fn relation(&self, name: &str) -> Option<&Relation> {
        self.relations
            .iter()
            .find(|relation| relation.name.eq_ignore_ascii_case(name))
    }

    /// The relation called `name`, to change.
    pub(crate) fn relation_mut(&mut self, name: &str) -> Option<&mut Relation> {
        self.relations
            .iter_mut()
            .find(|relation| relation.name.eq_ignore_ascii_case(name))
    }

    /// The table called `name`, which `kind` reads or writes; refused for a view or a name the case did not define.
    pub(crate) fn table(&self, name: &str, kind: &str) -> Result<&Relation, Refusal> {
        match self.relation(name) {
            Some(relation) if !relation.view => Ok(relation),
            Some(_) => Err(refused(kind, format!("`{name}` is a view, not a table"))),
            None => Err(refused(
                kind,
                format!("this script doesn't define table `{name}`"),
            )),
        }
    }

    /// Whether a table, view or index is called `name`, which SQLite keeps in one namespace.
    pub(crate) fn taken(&self, name: &str) -> bool {
        self.relation(name).is_some()
            || self
                .indexes
                .iter()
                .any(|index| index.name.eq_ignore_ascii_case(name))
    }

    /// The indexes on table `name`.
    pub(crate) fn indexes_on(&self, name: &str) -> Vec<&Index> {
        self.indexes
            .iter()
            .filter(|index| index.table.eq_ignore_ascii_case(name))
            .collect()
    }

    /// The keys of `relation`: its PRIMARY KEY and UNIQUE constraints and its unique indexes.
    pub(crate) fn keys(&self, relation: &Relation) -> Vec<Key> {
        let indexed = self
            .indexes_on(&relation.name)
            .into_iter()
            .filter(|index| index.unique)
            .map(|index| Key {
                columns: index.columns.clone(),
                primary: false,
            });
        relation.keys.iter().cloned().chain(indexed).collect()
    }

    /// Whether a constraint may refuse a row written to `relation`: a NOT NULL column, a key or a CHECK.
    pub(crate) fn holds_constraints(&self, relation: &Relation) -> bool {
        relation.checked
            || relation.columns.iter().any(|column| column.not_null)
            || !self.keys(relation).is_empty()
    }

    /// Refuses, for `kind`, where a view reads relation `name`, which SQLite reads again by name each time and DuckDB as it was bound.
    pub(crate) fn unviewed(&self, name: &str, kind: &str) -> Result<(), Refusal> {
        match self
            .relations
            .iter()
            .find(|relation| relation.view && named_in(&relation.reads, name))
        {
            Some(view) => Err(refused(
                kind,
                format!(
                    "the view `{}` reads `{name}`, which SQLite binds again on each read and DuckDB keeps as it was bound",
                    view.name
                ),
            )),
            None => Ok(()),
        }
    }

    /// Drops the table or view `name` from the catalog, with its indexes; refused for a name of another kind or schema, a missing name without `IF EXISTS`, or a relation a view reads.
    pub(crate) fn drop_relation(
        &mut self,
        (name, schema): (&str, Option<bool>),
        (view, if_exists): (bool, bool),
    ) -> Result<(), Refusal> {
        let kind = match view {
            true => "drop_view",
            false => "drop_table",
        };
        match self.relation(name) {
            Some(relation)
                if relation.view == view
                    && schema.is_none_or(|temporary| temporary == relation.temporary) =>
            {
                self.unviewed(name, kind)?;
                self.relations
                    .retain(|relation| !relation.name.eq_ignore_ascii_case(name));
                self.indexes
                    .retain(|index| !index.table.eq_ignore_ascii_case(name));
                Ok(())
            }
            None if if_exists && !self.taken(name) => Ok(()),
            _ => Err(refused(
                kind,
                format!(
                    "`{name}` is missing, of another kind or in the other schema, which both engines refuse with errors of their own"
                ),
            )),
        }
    }

    /// The relations a query of an effect statement may name.
    pub(crate) fn scope_relations(&self) -> Rc<Vec<scope::Relation>> {
        Rc::new(
            self.relations
                .iter()
                .map(|relation| scope::Relation {
                    name: relation.name.clone(),
                    columns: relation.read_columns(),
                    rows: None,
                    literal: false,
                })
                .collect(),
        )
    }

    /// The scope a query of statement `source` reads in, naming the case's relations.
    pub(crate) fn query_scope(&self, source: &str) -> Scope {
        Scope {
            relations: self.scope_relations(),
            source: Rc::from(source),
            ..Scope::default()
        }
    }

    /// The scope of an expression over one row of `relation`, which the statement calls `name`.
    pub(crate) fn row_scope(&self, relation: &Relation, name: &str, source: &str) -> Scope {
        Scope {
            reads: vec![Read {
                name: Some(name.to_owned()),
                columns: relation.read_columns(),
                hidden: Vec::new(),
            }],
            rows: None,
            ..self.query_scope(source)
        }
    }

    /// Records that the statement writes rows SQLite and DuckDB hold to constraints, raising alike where one fails; refused inside a transaction, which DuckDB aborts on the error and SQLite keeps open.
    pub(crate) fn constrained(&self, kind: &str, log: &ProvenanceLog) -> Result<(), Refusal> {
        if self.before_transaction.is_some() {
            return Err(refused(
                kind,
                "a constraint may fail inside a transaction, which DuckDB then aborts and SQLite keeps open".to_owned(),
            ));
        }
        drop(log.rule(CONSTRAINT_RULE));
        Ok(())
    }

    /// Opens a transaction, keeping what is defined to restore on ROLLBACK; refused inside one, where both engines raise.
    pub(crate) fn begin(&mut self) -> Result<(), Refusal> {
        if self.before_transaction.is_some() {
            return Err(refused(
                "transaction",
                "no rule converts BEGIN inside a transaction, which both engines refuse with errors of their own".to_owned(),
            ));
        }
        self.before_transaction = Some((self.relations.clone(), self.indexes.clone()));
        Ok(())
    }

    /// Ends the open transaction, a rollback restoring what it began with; refused outside one, where both engines raise.
    pub(crate) fn end(&mut self, kind: &str, commit: bool) -> Result<(), Refusal> {
        let Some((relations, indexes)) = self.before_transaction.take() else {
            return Err(refused(
                kind,
                format!(
                    "no rule converts {} outside a transaction, which both engines refuse with errors of their own",
                    kind.to_ascii_uppercase()
                ),
            ));
        };
        if !commit {
            self.relations = relations;
            self.indexes = indexes;
        }
        Ok(())
    }
}

/// Whether `name` is among `names`, compared without regard to ASCII case.
fn named_in(names: &[String], name: &str) -> bool {
    names.iter().any(|other| other.eq_ignore_ascii_case(name))
}
