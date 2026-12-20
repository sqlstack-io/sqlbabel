//! The tables, views and datasets an effect case has made, as each later statement reads them.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::support::scope::{Columns, Scope};
use crate::duckdb::conversion::_helpers::support::text::quoted;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, identifier, outside, refused, understood,
};
use crate::duckdb::conversion::constants::{DEFAULT_CATALOG, DEFAULT_DATASET};
use crate::duckdb::conversion::models::{Constant, DuckdbType};

/// A table or view the case made: the BigQuery dataset holding it, its name and its columns.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Table {
    /// The dataset: `main` for DuckDB's default schema, else the schema the case created.
    pub(crate) dataset: String,
    /// The name, lowercase.
    pub(crate) name: String,
    /// Each column's name and DuckDB type, in order.
    pub(crate) columns: Columns,
    /// Whether it is a view, which no statement writes rows to.
    pub(crate) view: bool,
    /// What each column's BigQuery definition holds besides its name and type, in the order of `columns`.
    pub(crate) options: Vec<ColumnOptions>,
    /// The rows it holds while each statement that wrote it inserted VALUES: each row's value of each column in the order of `columns`, `None` for one known only when it runs. `None` for a view, a table made from a query, and once another statement may have changed its rows.
    pub(crate) rows: Option<Vec<Vec<Option<Constant>>>>,
}

impl Table {
    /// Whether it is defined as `other` is, whatever rows either holds.
    pub(crate) fn defined_as(&self, other: &Table) -> bool {
        (
            &self.dataset,
            &self.name,
            &self.columns,
            self.view,
            &self.options,
        ) == (
            &other.dataset,
            &other.name,
            &other.columns,
            other.view,
            &other.options,
        )
    }
}

/// A column's `NOT NULL` and constant `DEFAULT`, as BigQuery SQL.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ColumnOptions {
    pub(crate) not_null: bool,
    pub(crate) default: Option<String>,
}

impl ColumnOptions {
    /// The options as written after a column's type, such as ` NOT NULL DEFAULT 1`.
    pub(crate) fn suffix(&self) -> String {
        let mut sql = String::new();
        if self.not_null {
            sql.push_str(" NOT NULL");
        }
        if let Some(default) = &self.default {
            sql.push_str(&format!(" DEFAULT {default}"));
        }
        sql
    }
}

/// Everything the case's statements made so far.
#[derive(Clone, Debug, Default)]
pub(crate) struct Catalog {
    /// The tables and views, in the order they were made.
    pub(crate) tables: Vec<Table>,
    /// The datasets the case created besides `main`.
    pub(crate) datasets: Vec<String>,
    /// The variables the script declared, in the order it declared them.
    pub(crate) variables: Vec<Variable>,
    /// Whether the statements run as one BigQuery script, as the statements under test do and the setup does not.
    pub(crate) scripted: bool,
    /// Whether the script ran a statement other than `DECLARE`, after which BigQuery declares no variable.
    pub(crate) begun: bool,
    /// Whether a transaction is open.
    pub(crate) transaction: bool,
    /// The statements the script prepared, in the order it prepared them.
    pub(crate) prepared: Vec<Prepared>,
}

/// A statement `PREPARE` named, lowercase, with its parameters in the order DuckDB numbers them, and the table it inserts into as it was when prepared.
#[derive(Clone, Debug)]
pub(crate) struct Prepared {
    pub(crate) name: String,
    pub(crate) parameters: Vec<Parameter>,
    pub(crate) table: Table,
}

/// A parameter of a prepared statement: DuckDB's key, its number or its name, and the number where it has one; the BigQuery parameter written for it; and the column it fills, whose type DuckDB gives it.
#[derive(Clone, Debug)]
pub(crate) struct Parameter {
    pub(crate) key: String,
    pub(crate) number: Option<u64>,
    pub(crate) name: String,
    pub(crate) column: (String, DuckdbType),
}

/// A variable `SET VARIABLE` gave a literal: its name, lowercase, the literal it holds now, and the type it was declared with.
#[derive(Clone, Debug)]
pub(crate) struct Variable {
    pub(crate) name: String,
    /// The parse tree of the literal, which `getvariable` stands for.
    pub(crate) value: Value,
    pub(crate) data_type: DuckdbType,
}

impl Catalog {
    /// The variable `name` names, matched without case as DuckDB and BigQuery both match it.
    pub(crate) fn variable(&self, name: &str) -> Option<&Variable> {
        self.variables
            .iter()
            .find(|variable| variable.name.eq_ignore_ascii_case(name))
    }

    /// The statement `name` names, matched without case as DuckDB matches it.
    pub(crate) fn prepared(&self, name: &str) -> Option<&Prepared> {
        self.prepared
            .iter()
            .find(|prepared| prepared.name.eq_ignore_ascii_case(name))
    }

    /// Gives the declared variable `name` the literal `value`.
    pub(crate) fn set(&mut self, name: &str, value: Value) {
        if let Some(variable) = self
            .variables
            .iter_mut()
            .find(|variable| variable.name.eq_ignore_ascii_case(name))
        {
            variable.value = value;
        }
    }

    /// The table or view `name` names, if the case made one.
    pub(crate) fn find(&self, (dataset, name): (&str, &str)) -> Option<&Table> {
        self.tables
            .iter()
            .find(|table| table.dataset == dataset && table.name == name)
    }

    /// The table `name` names, which a statement writes rows to; a refusal where the case made no such table.
    pub(crate) fn table(&self, name: (&str, &str)) -> Result<&Table, Refusal> {
        match self.find(name) {
            Some(table) if !table.view => Ok(table),
            Some(_) => Err(refused(
                "table",
                format!(
                    "{} is a view, which no statement writes rows to",
                    path(name)
                ),
            )),
            None => Err(refused(
                "table",
                format!("no statement before this one made a table {}", path(name)),
            )),
        }
    }

    /// The catalog without `name`.
    pub(crate) fn without(&self, (dataset, name): (&str, &str)) -> Self {
        Self {
            tables: self
                .tables
                .iter()
                .filter(|table| !(table.dataset == dataset && table.name == name))
                .cloned()
                .collect(),
            ..self.clone()
        }
    }

    /// The catalog without its views. A DuckDB view reads its tables' columns again each time it is read, where the converted view keeps the columns it was made with, so after a statement that replaces, alters, renames or drops an object no later statement may read a view.
    pub(crate) fn without_views(&self) -> Self {
        Self {
            tables: self
                .tables
                .iter()
                .filter(|table| !table.view)
                .cloned()
                .collect(),
            ..self.clone()
        }
    }

    /// The catalog after a statement that may change any table's rows: none of their rows known.
    pub(crate) fn rows_unknown(&self) -> Self {
        let mut next = self.clone();
        for table in &mut next.tables {
            table.rows = None;
        }
        next
    }

    /// The catalog after a statement that may change the rows of `table` (its dataset and name) alone: its rows not known.
    pub(crate) fn rows_changed(&self, (dataset, name): (&str, &str)) -> Self {
        let mut next = self.clone();
        for table in &mut next.tables {
            if table.dataset == dataset && table.name == name {
                table.rows = None;
            }
        }
        next
    }

    /// The catalog with `table` in place of any object of its name.
    pub(crate) fn with(&self, table: Table) -> Self {
        let mut next = self.without((&table.dataset, &table.name));
        next.tables.push(table);
        next
    }

    /// The scope a query in an effect statement reads: every table and view, by name, those outside the default dataset only under their schema; `anonymous` where its column names show nowhere, as in `INSERT ... SELECT`.
    pub(crate) fn scope(&self, anonymous: bool) -> Scope {
        Scope {
            anonymous,
            catalog: self.tables.iter().map(relation).collect(),
            ..Scope::default()
        }
    }
}

/// The scope of one table read alone, its columns written bare.
pub(crate) fn relation(table: &Table) -> Scope {
    Scope {
        columns: table.columns.clone(),
        relation: Some(table.name.clone()),
        dataset: Some(table.dataset.clone()),
        ..Scope::default()
    }
}

/// The BigQuery path of a table: its dataset, then its name.
pub(crate) fn path((dataset, name): (&str, &str)) -> String {
    format!("{}.{}", quoted(dataset), quoted(name))
}

/// A table's dataset and name from a name node: `t`, `s.t`, or `memory.s.t` in DuckDB's own in-memory catalog.
pub(crate) fn qualified(node: &Value) -> Result<(String, String), Refusal> {
    let name = understood(node, "table", &["name", "schema", "catalog"])?;
    match field(name, "catalog") {
        Value::Null => {}
        catalog if object_name(catalog)? == DEFAULT_CATALOG => {}
        _ => {
            return Err(refused(
                "table",
                "the name reaches a catalog other than the case's own database".to_owned(),
            ));
        }
    }
    let dataset = match field(name, "schema") {
        Value::Null => DEFAULT_DATASET.to_owned(),
        schema => object_name(schema)?,
    };
    Ok((dataset, object_name(field(name, "name"))?))
}

/// An object's name as BigQuery holds it, which must be lowercase: DuckDB matches names without case, BigQuery with it.
pub(crate) fn object_name(node: &Value) -> Result<String, Refusal> {
    let name = identifier(node)?;
    match name == name.to_ascii_lowercase() {
        true => Ok(name),
        false => Err(refused(
            "identifier",
            format!(
                "BigQuery matches the name `{name}` by case where DuckDB does not, so only lowercase names convert"
            ),
        )),
    }
}

/// The DuckDB type of a column definition, among those a BigQuery column holds with the same values.
pub(crate) fn stored(data_type: DuckdbType) -> Result<DuckdbType, Refusal> {
    match data_type {
        DuckdbType::Boolean
        | DuckdbType::Signed { bits: 32 | 64 }
        | DuckdbType::Double
        | DuckdbType::Varchar
        | DuckdbType::Date => Ok(data_type),
        other => Err(outside(
            "column",
            format!("no rule stores a {} column in BigQuery", other.name()),
        )),
    }
}
