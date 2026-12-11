//! What an expression can see: the columns of the relation it reads and the variables `WITH(...)` binds.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::bigquery::conversion::_helpers::support::tree::quoted;
use crate::bigquery::conversion::models::{BigqueryType, Emitted};

/// A relation's columns: the name as defined, and the BigQuery type.
pub(crate) type Columns = Vec<(String, BigqueryType)>;

/// The columns a query block reads, its outputs and the variables around an expression.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scope {
    /// The columns of the one relation the block reads, in order.
    pub(crate) columns: Columns,
    /// The block's own output names and expressions, which `ORDER BY` may name.
    pub(crate) outputs: Vec<(String, Emitted)>,
    /// The variables of the `WITH(...)` expressions around the expression, innermost last.
    pub(crate) variables: Vec<(String, Emitted)>,
    /// The windows the block's WINDOW clause names, as written.
    pub(crate) windows: Vec<(String, serde_json::Value)>,
    /// The name a qualified column reads the block's relation by.
    pub(crate) qualifier: Option<String>,
    /// The tables the statement's WITH names, which a subquery may read.
    pub(crate) relations: Vec<(String, Columns)>,
}

impl Scope {
    /// The column or variable `name`, compared without case as BigQuery compares names.
    pub(crate) fn read(&self, name: &str) -> Result<Emitted, String> {
        if let Some((_, variable)) = self
            .variables
            .iter()
            .rev()
            .find(|(variable, _)| variable.eq_ignore_ascii_case(name))
        {
            return Ok(variable.clone());
        }
        let mut found = self
            .columns
            .iter()
            .filter(|(column, _)| column.eq_ignore_ascii_case(name));
        match (found.next(), found.next()) {
            (Some((column, data_type)), None) => Ok(Emitted {
                sql: quoted(column),
                data_type: *data_type,
                constant: None,
            }),
            (None, _) => Err(format!("`{name}` names no column the query reads")),
            (Some(_), Some(_)) => Err(format!("`{name}` names several columns the query reads")),
        }
    }

    /// The block's one output called `name`, compared without case.
    pub(crate) fn output(&self, name: &str) -> Option<&Emitted> {
        let mut found = self
            .outputs
            .iter()
            .filter(|(output, _)| output.eq_ignore_ascii_case(name));
        match (found.next(), found.next()) {
            (Some((_, output)), None) => Some(output),
            _ => None,
        }
    }
}

/// Where an expression is converted.
#[derive(Clone, Copy)]
pub(crate) struct Site<'a> {
    /// The record of rules applied.
    pub(crate) log: &'a ProvenanceLog,
    /// What the expression reads.
    pub(crate) scope: &'a Scope,
    /// Whether a bare name may be one of the block's output names, as in `ORDER BY`.
    pub(crate) outputs: bool,
}
