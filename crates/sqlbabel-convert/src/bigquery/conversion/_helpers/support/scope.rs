//! What an expression can see: the columns of the relation it reads and the variables `WITH(...)` binds.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::duckdb::profile::main::duckdb_builtin_function::duckdb_builtin_function;

use crate::bigquery::conversion::_helpers::support::tree::quoted;
use crate::bigquery::conversion::constants::DEFAULT_DATASET;
use crate::bigquery::conversion::models::{BigqueryType, Emitted};

/// A relation's columns: the name as defined, and the BigQuery type.
pub(crate) type Columns = Vec<(String, BigqueryType)>;
/// Each row of a literal input in column order.
pub(crate) type Fixture = std::sync::Arc<[Vec<Emitted>]>;

/// A SQL function the effect case made, which a call reads as a DuckDB macro of the same name.
#[derive(Clone, Debug)]
pub(crate) struct UserFunction {
    /// A persistent function's dataset; `None` for a TEMP function.
    pub(crate) dataset: Option<String>,
    pub(crate) name: String,
    /// Each parameter's name and type, in order.
    pub(crate) parameters: Vec<(String, BigqueryType)>,
    /// The type a scalar function returns.
    pub(crate) returns: BigqueryType,
    /// A table function's columns; `None` for a scalar function.
    pub(crate) columns: Option<Columns>,
    /// Whether it is an aggregate function, whose call aggregates its query block's rows.
    pub(crate) aggregate: bool,
    /// The relations its body reads, as dataset and name, whose columns its converted SQL assumes.
    pub(crate) reads: Vec<(String, String)>,
    /// Whether a persistent function's body names a table without its dataset, so that no rule converts a call of it.
    pub(crate) unqualified: bool,
}

impl UserFunction {
    /// The macro's name as DuckDB SQL.
    pub(crate) fn sql(&self) -> String {
        macro_name(self.dataset.as_deref(), &self.name)
    }
}

/// The DuckDB macro of the function `name` in `dataset`, `None` for a TEMP function: after its schema for a persistent function, so that a call reads it and no other. DuckDB reads a TEMP macro or one in `main` before its built-in function of that name, so such a macro named as a built-in takes `#bq` after its name, which BigQuery allows in no function name.
pub(crate) fn macro_name(dataset: Option<&str>, name: &str) -> String {
    let own = match dataset.is_none_or(|dataset| dataset == DEFAULT_DATASET)
        && duckdb_builtin_function(name)
    {
        true => quoted(&format!("{name}#bq")),
        false => quoted(name),
    };
    match dataset {
        Some(dataset) => format!("{}.{own}", quoted(dataset)),
        None => own,
    }
}

/// The columns a query block reads, its outputs and the variables around an expression.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scope {
    /// The literal input of a direct read, absent after joins or reshaping.
    pub(crate) input_rows: Option<Fixture>,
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
    /// The SQL functions the effect case made, which a call may name.
    pub(crate) functions: Vec<UserFunction>,
    /// The joined relations by the name each is read by; empty when the block reads one relation.
    pub(crate) tables: Vec<(String, Columns)>,
    /// The columns a join's USING merges, which an unqualified name reads.
    pub(crate) merged: Vec<(String, Emitted)>,
    /// In a subquery's WHERE clause only, the scope of the query block around the subquery, whose columns the clause reads by its relation's name. Elsewhere, such as in an aggregate DuckDB would compute over the outer rows, a read of the outer block is refused.
    pub(crate) outer: Option<Box<Scope>>,
}

impl Scope {
    /// A bare clock name might instead refer to an output, a local binding or an enclosing column.
    pub(crate) fn binds_name(&self, name: &str) -> bool {
        self.holds(name)
            || self.output(name).is_some()
            || self
                .outer
                .as_ref()
                .is_some_and(|outer| outer.binds_name(name))
    }

    /// The column or variable `name`, compared without case as BigQuery compares names; a name the block does not hold is read from the block around it.
    pub(crate) fn read(&self, name: &str) -> Result<Emitted, String> {
        match &self.outer {
            Some(outer) if !self.holds(name) => self.enclosing(outer, None, name),
            _ => self.read_own(name),
        }
    }

    /// The column `name` of the relation `table` that the block around this one reads, when this block reads no relation of that name; `None` when that block does not read `table` either.
    pub(crate) fn read_enclosing(
        &self,
        table: &str,
        name: &str,
    ) -> Option<Result<Emitted, String>> {
        let outer = self.outer.as_deref()?;
        outer
            .has_table(table)
            .then(|| self.enclosing(outer, Some(table), name))
    }

    /// A name read from the block around a subquery, always qualified by that block's relation, so that DuckDB cannot read it from one of the subquery's own; refused unless the relation has a name the subquery does not also read.
    fn enclosing(&self, outer: &Scope, table: Option<&str>, name: &str) -> Result<Emitted, String> {
        let qualifier = match (table, outer.tables.is_empty(), &outer.qualifier) {
            (Some(table), false, _) => table,
            (_, true, Some(qualifier)) => qualifier.as_str(),
            _ => {
                return Err(format!(
                    "`{name}` names a column of the query block around the subquery that no rule reads unqualified"
                ));
            }
        };
        if self.has_table(qualifier)
            || outer
                .variables
                .iter()
                .any(|(variable, _)| variable.eq_ignore_ascii_case(name))
        {
            return Err(format!(
                "`{qualifier}.{name}` is not one column of the query block around the subquery"
            ));
        }
        if !outer.tables.is_empty() {
            return outer.read_qualified(qualifier, name);
        }
        outer
            .columns
            .iter()
            .find(|(column, _)| column.eq_ignore_ascii_case(name))
            .map(|(column, data_type)| column_of(Some(qualifier), column, *data_type))
            .ok_or_else(|| {
                format!(
                    "`{qualifier}.{name}` names no column the query block around the subquery reads"
                )
            })
    }

    /// Whether the block itself holds a variable or column called `name`.
    fn holds(&self, name: &str) -> bool {
        let named = |(held, _): &(String, BigqueryType)| held.eq_ignore_ascii_case(name);
        self.variables
            .iter()
            .chain(&self.merged)
            .any(|(held, _)| held.eq_ignore_ascii_case(name))
            || self.columns.iter().any(named)
            || self
                .tables
                .iter()
                .any(|(_, columns)| columns.iter().any(named))
    }

    /// The column or variable `name` among the block's own.
    fn read_own(&self, name: &str) -> Result<Emitted, String> {
        if let Some((_, variable)) = self
            .variables
            .iter()
            .rev()
            .find(|(variable, _)| variable.eq_ignore_ascii_case(name))
        {
            return Ok(variable.clone());
        }
        if !self.tables.is_empty() {
            return self.read_joined(name);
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

    /// Whether `table` names the relation, or one of the joined relations, the block reads.
    pub(crate) fn has_table(&self, table: &str) -> bool {
        match self.tables.is_empty() {
            true => self
                .qualifier
                .as_ref()
                .is_some_and(|qualifier| qualifier.eq_ignore_ascii_case(table)),
            false => self
                .tables
                .iter()
                .any(|(qualifier, _)| qualifier.eq_ignore_ascii_case(table)),
        }
    }

    /// The column `name` of the relation `table`, which [`Scope::has_table`] names.
    pub(crate) fn read_qualified(&self, table: &str, name: &str) -> Result<Emitted, String> {
        let (qualifier, columns) = match self.tables.is_empty() {
            true => (None, &self.columns),
            false => {
                let mut found = None;
                for (qualifier, columns) in &self.tables {
                    if qualifier.eq_ignore_ascii_case(table) {
                        found = Some((Some(qualifier.as_str()), columns));
                    }
                }
                found.ok_or_else(|| format!("`{table}` names no relation the query reads"))?
            }
        };
        for (column, data_type) in columns {
            if column.eq_ignore_ascii_case(name) {
                return Ok(column_of(qualifier, column, *data_type));
            }
        }
        Err(format!("`{table}.{name}` names no column the query reads"))
    }

    /// An unqualified name over joined relations: a USING column, else the one relation's column of that name.
    fn read_joined(&self, name: &str) -> Result<Emitted, String> {
        for (merged, emitted) in self.merged.iter().rev() {
            if merged.eq_ignore_ascii_case(name) {
                return Ok(emitted.clone());
            }
        }
        let mut found: Vec<Emitted> = Vec::new();
        for (qualifier, columns) in &self.tables {
            for (column, data_type) in columns {
                if column.eq_ignore_ascii_case(name) {
                    found.push(column_of(Some(qualifier), column, *data_type));
                }
            }
        }
        match found.as_slice() {
            [one] => Ok(one.clone()),
            [] => Err(format!("`{name}` names no column the query reads")),
            _ => Err(format!("`{name}` names several columns the query reads")),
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

/// A column read by its name, qualified by its relation's when the block joins several.
fn column_of(qualifier: Option<&str>, column: &str, data_type: BigqueryType) -> Emitted {
    let sql = match qualifier {
        Some(qualifier) => format!("{}.{}", quoted(qualifier), quoted(column)),
        None => quoted(column),
    };
    Emitted {
        sql,
        data_type,
        constant: None,
    }
}
