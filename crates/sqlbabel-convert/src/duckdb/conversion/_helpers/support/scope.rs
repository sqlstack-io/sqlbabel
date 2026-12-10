//! What an expression can see: the columns of the relation it reads.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::duckdb::conversion::_helpers::support::text::quoted;
use crate::duckdb::conversion::models::{DuckdbOptions, DuckdbType, Emitted, Field, ListNull};

/// A relation's columns: the name as defined, and the DuckDB type.
pub(crate) type Columns = Vec<(String, DuckdbType)>;

/// The columns a query block reads and its outputs.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scope {
    /// The columns of the one relation the block reads, in order.
    pub(crate) columns: Columns,
    /// The relation's name, which may qualify a column unless `alias` hides it.
    pub(crate) relation: Option<String>,
    /// The alias `FROM` gives the relation, the only name that then qualifies a column.
    pub(crate) alias: Option<String>,
    /// The block's own output names and expressions, which `ORDER BY` may name.
    pub(crate) outputs: Vec<(String, Emitted)>,
    /// The columns whose every value is known and none NULL.
    pub(crate) never_null: Vec<String>,
    /// The columns whose known values are all distinct and none NULL, which order rows with no ties.
    pub(crate) distinct: Vec<String>,
    /// The lambda parameters in scope, innermost last, each hiding a column or an outer parameter of its name.
    pub(crate) bound: Vec<(String, Emitted)>,
    /// The aliases of the converted subqueries the expression sits in, which an inner alias must not repeat.
    pub(crate) aliases: Vec<String>,
    /// The windows the block's `WINDOW` clause names, each with its parse tree, which `OVER name` writes out in place.
    pub(crate) windows: Vec<(String, Value)>,
    /// The fields of each STRUCT column, by column name, each with no SQL.
    pub(crate) structs: Vec<(String, Vec<Field>)>,
    /// How the block groups its rows.
    pub(crate) grouping: Grouping,
    /// The scope of the block a subquery sits in, whose columns a correlated reference reads.
    pub(crate) outer: Option<Box<Scope>>,
    /// Whether the block is a subquery, whose select-list names show nowhere, so an expression needs none.
    pub(crate) anonymous: bool,
}

/// How a block groups its rows, which decides whether DuckDB's optimizer rewrites an `avg` as `sum / count`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Grouping {
    /// No `GROUP BY`, or one leaving no key: the optimizer rewrites every plain `avg`.
    #[default]
    Whole,
    /// `GROUP BY` keys, the block holding this many aggregate calls: the optimizer rewrites an `avg` only beside another aggregate.
    Keys(usize),
    /// `ROLLUP`, `CUBE`, `GROUPING SETS` or no key, whose grouping the optimizer may treat as none, or a `GROUP BY ALL` whose keys no rule decides.
    Sets,
}

impl Scope {
    /// The column `name`, compared without case as DuckDB compares names.
    pub(crate) fn read(&self, name: &str) -> Result<Emitted, String> {
        if let Some((_, value)) = self
            .bound
            .iter()
            .rev()
            .find(|(bound, _)| bound.eq_ignore_ascii_case(name))
        {
            return Ok(value.clone());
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
                atomic: true,
                integer_literal: false,
                json_read: None,
                list_null: ListNull::Unknown,
                fields: self.struct_fields(column),
            }),
            (None, _) => Err(format!("`{name}` names no column the query reads")),
            (Some(_), Some(_)) => Err(format!("`{name}` names several columns the query reads")),
        }
    }

    /// The fields of the STRUCT column `column`, each read as `column.field`; an unnamed one with no SQL.
    fn struct_fields(&self, column: &str) -> Vec<Field> {
        let layout = self.structs.iter().find(|(name, _)| name == column);
        layout.map_or_else(Vec::new, |(_, fields)| {
            fields
                .iter()
                .map(|member| Field {
                    sql: match member.name.is_empty() {
                        true => String::new(),
                        false => format!("{}.{}", quoted(column), quoted(&member.name)),
                    },
                    ..member.clone()
                })
                .collect()
        })
    }

    /// `base`, or `base` with the first number that makes it so, naming no column, parameter or alias in scope: an alias that hides nothing the expression reads.
    pub(crate) fn fresh(&self, base: &str) -> String {
        let taken = |name: &str| {
            self.columns
                .iter()
                .map(|(column, _)| column.as_str())
                .chain(self.bound.iter().map(|(bound, _)| bound.as_str()))
                .chain(self.aliases.iter().map(String::as_str))
                .any(|other| other.eq_ignore_ascii_case(name))
        };
        (0..)
            .map(|number| match number {
                0 => base.to_owned(),
                number => format!("{base}{number}"),
            })
            .find(|name| !taken(name))
            .unwrap_or_default()
    }

    /// Column `name` of the nearest enclosing block that holds one, read by a correlated reference: under `qualifier` where given, the alias or relation that block reads, so BigQuery resolves it there too; `None` where no enclosing block matches.
    pub(crate) fn outer_read(
        &self,
        qualifier: Option<&str>,
        name: &str,
    ) -> Option<Result<Emitted, String>> {
        let mut outer = self.outer.as_deref();
        while let Some(block) = outer {
            let named = block.alias.as_ref().or(block.relation.as_ref());
            let found = match qualifier {
                Some(qualifier) => named.is_some_and(|named| named.eq_ignore_ascii_case(qualifier)),
                None => block
                    .columns
                    .iter()
                    .any(|(column, _)| column.eq_ignore_ascii_case(name)),
            };
            if found {
                return Some(block.read(name).map(|read| match qualifier {
                    Some(qualifier) => Emitted {
                        sql: format!("{}.{}", quoted(qualifier), read.sql),
                        ..read
                    },
                    None => read,
                }));
            }
            outer = block.outer.as_deref();
        }
        None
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
    /// What the caller lets the conversion rely on.
    pub(crate) options: DuckdbOptions,
    /// Whether an aggregate may compute over the block's groups here: in the select list, `HAVING` and `ORDER BY`, not in `WHERE` or inside another aggregate.
    pub(crate) aggregates: bool,
}
