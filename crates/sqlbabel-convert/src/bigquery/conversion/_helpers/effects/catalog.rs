//! What an effect case's statements have made so far: its datasets, and its tables and views with their columns.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::queries::query::Relation as Readable;
use crate::bigquery::conversion::_helpers::support::scope::{Columns, UserFunction};
use crate::bigquery::conversion::_helpers::support::tree::{
    field, identifier, outside, quoted, refused, understood,
};
use crate::bigquery::conversion::constants::DEFAULT_DATASET;
use crate::bigquery::conversion::models::{BigqueryType, Emitted};

/// A table's column: its name, its type, whether it is `NOT NULL`, its default as DuckDB SQL, and the limit of a parameterized type.
#[derive(Clone, Debug)]
pub(crate) struct Column {
    pub(crate) name: String,
    pub(crate) data_type: BigqueryType,
    pub(crate) required: bool,
    pub(crate) default: Option<Emitted>,
    pub(crate) limit: Option<Limit>,
}

/// The limit a parameterized type sets on the values its column stores.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Limit {
    /// STRING(L) in characters, BYTES(L) in bytes.
    Length(u64),
    /// NUMERIC(P, S): a value rounds to `scale` places, then holds `precision - scale` integer digits at most.
    Digits { precision: u64, scale: u64 },
}

/// A table or view the case made, in its dataset, with the unenforced keys BigQuery records and DuckDB is not given.
#[derive(Clone, Debug)]
pub(crate) struct Relation {
    pub(crate) dataset: String,
    pub(crate) name: String,
    pub(crate) view: bool,
    pub(crate) columns: Vec<Column>,
    /// The primary key's columns.
    pub(crate) primary_key: Option<Vec<String>>,
    /// Each foreign key's name.
    pub(crate) foreign_keys: Vec<String>,
    /// For a view, the relations its query reads, whose columns its converted SQL assumes.
    pub(crate) reads: Vec<Name>,
    /// For a view, whether its query names a table without its dataset: BigQuery makes such a view and rejects every read of it.
    pub(crate) unreadable: bool,
}

impl Relation {
    /// A table or view of `columns` named `name`, without keys.
    pub(crate) fn new((dataset, name): Name, view: bool, columns: Vec<Column>) -> Self {
        Self {
            dataset,
            name,
            view,
            columns,
            primary_key: None,
            foreign_keys: Vec::new(),
            reads: Vec::new(),
            unreadable: false,
        }
    }

    /// The column `name`, compared without case as BigQuery compares column names.
    pub(crate) fn column(&self, name: &str) -> Option<&Column> {
        self.columns
            .iter()
            .find(|column| column.name.eq_ignore_ascii_case(name))
    }
}

/// The datasets past the default one, the relations, the SQL functions, and whether a transaction is open with the catalog as it began.
#[derive(Clone, Debug, Default)]
pub(crate) struct Catalog {
    pub(crate) datasets: Vec<String>,
    pub(crate) relations: Vec<Relation>,
    pub(crate) functions: Vec<UserFunction>,
    pub(crate) began: Option<Box<Catalog>>,
}

/// A relation's name: its dataset, the default one where the statement names none, and its own name.
pub(crate) type Name = (String, String);

impl Catalog {
    /// The relation `name`. BigQuery compares table names with case, DuckDB without, so a name matching another only without case is refused.
    pub(crate) fn find(&self, name: &Name) -> Result<Option<&Relation>, Refusal> {
        let mut found = None;
        for relation in &self.relations {
            if relation.dataset == name.0 && relation.name.eq_ignore_ascii_case(&name.1) {
                match relation.name == name.1 {
                    true => found = Some(relation),
                    false => {
                        return Err(outside(
                            "table",
                            format!(
                                "`{}` and `{}` are two tables in BigQuery and one in DuckDB",
                                relation.name, name.1
                            ),
                        ));
                    }
                }
            }
        }
        Ok(found)
    }

    /// The table, not view, `name`, which must exist.
    pub(crate) fn table(&self, name: &Name) -> Result<&Relation, Refusal> {
        match self.find(name)? {
            Some(relation) if !relation.view => Ok(relation),
            Some(_) => Err(refused(
                "table",
                format!("`{}` is a view, which no rule writes to", name.1),
            )),
            None => Err(unknown(name)),
        }
    }

    /// The table `name`, to change.
    pub(crate) fn table_mut(&mut self, name: &Name) -> Result<&mut Relation, Refusal> {
        self.table(name)?;
        self.relations
            .iter_mut()
            .find(|relation| relation.dataset == name.0 && relation.name == name.1)
            .ok_or_else(|| unknown(name))
    }

    /// Removes the relation `name`, if it exists.
    pub(crate) fn remove(&mut self, name: &Name) {
        self.relations
            .retain(|relation| !(relation.dataset == name.0 && relation.name == name.1));
    }

    /// Whether the dataset `dataset` exists: the default one, or one the case made.
    pub(crate) fn has_dataset(&self, dataset: &str) -> bool {
        dataset == DEFAULT_DATASET || self.datasets.iter().any(|made| made == dataset)
    }

    /// The relations as a query reads them: by name in the default dataset, else as `dataset.name`, then the default dataset's again as `dataset.name`. A view BigQuery cannot read is left out, so that a read of it is refused.
    pub(crate) fn readable(&self) -> Vec<Readable> {
        let readable = || {
            self.relations
                .iter()
                .filter(|relation| !relation.unreadable)
        };
        let columns = |relation: &Relation| -> Columns {
            relation
                .columns
                .iter()
                .map(|column| (column.name.clone(), column.data_type))
                .collect()
        };
        let named = readable().map(|relation| {
            let name = match relation.dataset == DEFAULT_DATASET {
                true => relation.name.clone(),
                false => format!("{}.{}", relation.dataset, relation.name),
            };
            (name, columns(relation))
        });
        let qualified = readable()
            .filter(|relation| relation.dataset == DEFAULT_DATASET)
            .map(|relation| {
                (
                    format!("{DEFAULT_DATASET}.{}", relation.name),
                    columns(relation),
                )
            });
        named.chain(qualified).collect()
    }

    /// Refuses a change to the columns or the name of `name` where a view or function reads it, as its SQL was converted for the columns it had.
    pub(crate) fn unread(&self, name: &Name, change: &str) -> Result<(), Refusal> {
        if let Some(function) = self
            .functions
            .iter()
            .find(|function| function.reads.contains(name))
        {
            return Err(refused(
                "function",
                format!(
                    "the function `{}` reads `{}`, and no rule converts {change} of a table a function reads",
                    function.name, name.1
                ),
            ));
        }
        match self
            .relations
            .iter()
            .find(|relation| relation.reads.contains(name))
        {
            Some(view) => Err(refused(
                "view",
                format!(
                    "the view `{}` reads `{}`, and no rule converts {change} of a table a view reads",
                    view.name, name.1
                ),
            )),
            None => Ok(()),
        }
    }
}

/// The dataset and name a table node names: `name`, or `dataset.name` of a dataset the case made; a project is refused, as the replay has no catalog by its name.
pub(crate) fn relation_name(node: &Value, catalog: &Catalog) -> Result<Name, Refusal> {
    let payload = understood(node, "table", &["name", "schema", "catalog"])?;
    if !field(payload, "catalog").is_null() {
        return Err(refused(
            "table",
            "no rule reads a table named with its project".to_owned(),
        ));
    }
    let name = identifier(field(payload, "name"))?;
    let dataset = match field(payload, "schema") {
        Value::Null => DEFAULT_DATASET.to_owned(),
        dataset => identifier(dataset)?,
    };
    match catalog.has_dataset(&dataset) {
        true => Ok((dataset, name)),
        false => Err(outside(
            "table",
            format!("`{dataset}` is no dataset the case made"),
        )),
    }
}

/// `name` as DuckDB SQL: the name alone in the default dataset, else after its schema.
pub(crate) fn written(name: &Name) -> String {
    match name.0 == DEFAULT_DATASET {
        true => quoted(&name.1),
        false => format!("{}.{}", quoted(&name.0), quoted(&name.1)),
    }
}

fn unknown(name: &Name) -> Refusal {
    outside("table", format!("`{}` is no table the case made", name.1))
}
