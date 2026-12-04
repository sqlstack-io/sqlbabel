//! What an expression can see: the columns of the relation it reads, and whether it may aggregate.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::databricks::conversion::_helpers::support::tree::quoted;
use crate::databricks::conversion::models::{DatabricksType, Emitted};

/// A relation's columns: the name as defined, and the Databricks type.
pub(crate) type Columns = Vec<(String, DatabricksType)>;

/// One relation a query block reads.
#[derive(Clone, Debug)]
pub(crate) struct Relation {
    /// The name the block calls it by; `None` for a set operation's result, which no qualifier names.
    pub(crate) name: Option<String>,
    /// Its columns, in order.
    pub(crate) columns: Columns,
}

/// The relations a query block reads, and whether it may aggregate.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scope {
    /// The relations, in the order the block joins them.
    pub(crate) relations: Vec<Relation>,
    /// The columns an unqualified name reads and `*` returns, in Databricks's order: each join's USING keys first, merged as the join kind merges them.
    pub(crate) visible: Vec<(String, Emitted)>,
    /// The block's own output names and expressions, which `ORDER BY` may name.
    pub(crate) outputs: Vec<(String, Emitted)>,
    /// The parameters of the lambdas around the expression, innermost last, with what each reads as.
    pub(crate) parameters: Vec<(String, Emitted)>,
    /// The SQL of the block's grouping columns in Databricks's order, which GROUPING and GROUPING_ID read; `None` unless its GROUP BY has ROLLUP, CUBE or GROUPING SETS.
    pub(crate) grouping: Option<Vec<String>>,
    /// The block's `GROUP BY` keys that call a function, by the function's name: Databricks names the column such a key writes after the function, as `window` for `GROUP BY window(...)`, so a read of that name that resolves to nothing is the key's to refuse.
    pub(crate) producers: Vec<(String, Value)>,
    /// Whether the block reads rows of inline VALUES, or a relation no rule traces to its rows: Databricks evaluates an expression on such rows before it folds a NULL operand away.
    pub(crate) reads_values: bool,
    /// Whether a column may read an expression defined elsewhere: of a subquery, a common table no fixture defines, a view, a PIVOT or a set operation. Databricks evaluates that expression where the column is read.
    pub(crate) derived: bool,
    /// Whether the block reads a join, or a table an effect case stores, by name: Databricks folds a NULL literal operand of `+` away there before it evaluates the other operand.
    pub(crate) folds_null: bool,
}

impl Scope {
    /// The scope of a block reading one relation, called `name` when a qualifier may name it.
    pub(crate) fn reading(name: Option<String>, columns: Columns) -> Self {
        let visible: Vec<(String, Emitted)> = columns
            .iter()
            .map(|(column, data_type)| (column.clone(), column_read(None, column, *data_type)))
            .collect();
        Scope {
            relations: vec![Relation { name, columns }],
            visible,
            outputs: Vec::new(),
            parameters: Vec::new(),
            grouping: None,
            producers: Vec::new(),
            reads_values: false,
            derived: false,
            folds_null: false,
        }
    }

    /// The column `name`, of the relation `qualifier` names or unqualified, as defined and as DuckDB reads it; `Err` says why none is.
    pub(crate) fn read(
        &self,
        qualifier: Option<&str>,
        name: &str,
    ) -> Result<(String, Emitted), String> {
        let Some(qualifier) = qualifier else {
            let mut found = self
                .visible
                .iter()
                .filter(|(column, _)| column.eq_ignore_ascii_case(name));
            return match (found.next(), found.next()) {
                (Some(column), None) => Ok(column.clone()),
                (None, _) => Err(format!("`{name}` names no column the query reads")),
                (Some(_), Some(_)) => {
                    Err(format!("`{name}` names several columns the query reads"))
                }
            };
        };
        let Some(relation) = self.relations.iter().find(|relation| {
            relation
                .name
                .as_deref()
                .is_some_and(|relation| relation.eq_ignore_ascii_case(qualifier))
        }) else {
            return Err(format!(
                "`{qualifier}.{name}` names no relation the query reads"
            ));
        };
        let mut found = relation
            .columns
            .iter()
            .filter(|(column, _)| column.eq_ignore_ascii_case(name));
        match (found.next(), found.next()) {
            (Some((column, data_type)), None) => {
                let table = self.qualified().then_some(qualifier);
                Ok((column.clone(), column_read(table, column, *data_type)))
            }
            _ => Err(format!(
                "`{qualifier}.{name}` names no column the query reads"
            )),
        }
    }

    /// Whether DuckDB must read a column qualified: the block reads several relations.
    pub(crate) fn qualified(&self) -> bool {
        self.relations.len() > 1
    }

    /// Whether any relation has a column called `name`, compared without case.
    pub(crate) fn names_column(&self, name: &str) -> bool {
        self.relations
            .iter()
            .any(|relation| named(&relation.columns, name).is_some())
    }

    /// The innermost lambda parameter called `name`, compared without case as Databricks does.
    pub(crate) fn parameter(&self, name: &str) -> Option<&Emitted> {
        self.parameters
            .iter()
            .rev()
            .find(|(parameter, _)| parameter.eq_ignore_ascii_case(name))
            .map(|(_, emitted)| emitted)
    }

    /// The `GROUP BY` key that writes the column `name`, compared without case.
    pub(crate) fn producer(&self, name: &str) -> Option<&Value> {
        self.producers
            .iter()
            .find(|(produced, _)| produced.eq_ignore_ascii_case(name))
            .map(|(_, key)| key)
    }

    /// The block's one output called `name`, compared without case.
    pub(crate) fn output(&self, name: &str) -> Option<&(String, Emitted)> {
        let mut found = self
            .outputs
            .iter()
            .filter(|(output, _)| output.eq_ignore_ascii_case(name));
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
    /// Whether an aggregate may appear here.
    pub(crate) aggregates: bool,
    /// Whether a bare name may be one of the block's output names, as in `ORDER BY`.
    pub(crate) outputs: bool,
    /// Whether a window function may appear: in the projection of a block without GROUP BY or HAVING.
    pub(crate) windows: bool,
    /// Whether an array's element order cannot show here: the array argument of an order-free reader such as SIZE.
    pub(crate) order_free: bool,
}

impl Site<'_> {
    /// The same site, where aggregates and windows may not appear: inside an aggregate's arguments.
    pub(crate) fn without_aggregates(self) -> Self {
        Site {
            aggregates: false,
            windows: false,
            order_free: false,
            ..self
        }
    }

    /// The same site, where an array's element order may show, or with `free` true cannot.
    pub(crate) fn order_free(self, free: bool) -> Self {
        Site {
            order_free: free,
            ..self
        }
    }
}

/// The first of `columns` called `name`, compared without case as Databricks does.
pub(crate) fn named<'a>(columns: &'a Columns, name: &str) -> Option<&'a (String, DatabricksType)> {
    columns
        .iter()
        .find(|(column, _)| column.eq_ignore_ascii_case(name))
}

/// How DuckDB reads the column `name` of the relation `table`, or unqualified.
pub(crate) fn column_read(table: Option<&str>, name: &str, data_type: DatabricksType) -> Emitted {
    let sql = match table {
        Some(table) => format!("{}.{}", quoted(table), quoted(name)),
        None => quoted(name),
    };
    Emitted {
        sql,
        data_type,
        literal: None,
    }
}
