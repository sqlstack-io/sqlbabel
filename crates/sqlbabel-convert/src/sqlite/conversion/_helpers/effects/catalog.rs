//! What an effect case's earlier statements defined: each table and view, with its columns' declared storage classes.

use crate::sqlite::conversion::_helpers::support::scope::Columns;

/// A table or view the case defined.
#[derive(Clone, Debug)]
pub(crate) struct Relation {
    /// Its name as written.
    pub(crate) name: String,
    /// Its columns, each with what conversion knows of its values.
    pub(crate) columns: Columns,
    /// Whether it is a view.
    pub(crate) view: bool,
}

/// The relations an effect case has defined so far, in order.
#[derive(Clone, Debug, Default)]
pub(crate) struct Catalog {
    pub(crate) relations: Vec<Relation>,
}
