//! What an expression can see: the columns of the relation it reads.

use std::cell::Cell;

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::duckdb::conversion::_helpers::support::text::quoted;
use crate::duckdb::conversion::constants::DEFAULT_DATASET;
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
    /// Whether an aggregate needs qualified inputs to distinguish them from result aliases.
    pub(crate) qualify_aggregates: bool,
    /// Input names hidden by a projection in QUALIFY or ORDER BY.
    pub(crate) shadowed: Vec<String>,
    /// Whether this block reused a projected subquery as a group or sort key.
    pub(crate) projected_group: Cell<bool>,
    /// The block's own output names and expressions, which `ORDER BY` may name.
    pub(crate) outputs: Vec<(String, Emitted)>,
    /// The columns whose every value is known and none NULL.
    pub(crate) never_null: Vec<String>,
    /// Upper bounds on the total positive counts or the longest list in a constant column.
    pub(crate) sequence_bounds: Vec<(String, i128)>,
    /// Maximum distinct non-NULL keys for columns with uniform frequencies in every group or list.
    pub(crate) uniform_keys: Vec<(String, u32)>,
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
    /// An operand of a placed FLOAT sum needs DuckDB's infinities before aggregation.
    pub(crate) float_sum_input: bool,
    /// Whether BigQuery may reject a sub-select around an operand here: a block that groups or removes repeated rows compares its expressions as written, and a join condition may read one relation only inside a sub-select.
    pub(crate) bare_operands: bool,
    /// The scope of the block a subquery sits in, whose columns a correlated reference reads.
    pub(crate) outer: Option<Box<Scope>>,
    /// Whether the block is a subquery, whose select-list names show nowhere, so an expression needs none.
    pub(crate) anonymous: bool,
    /// The relations `FROM` may name: the input fixture, then the CTEs in scope, each a scope reading it alone.
    pub(crate) catalog: Vec<Scope>,
    /// The relations a block joins, in order, each read under its name; empty where the block reads one relation, through `columns`.
    pub(crate) sources: Vec<Source>,
    /// The names a column alias list gives the block's first results, in place of its select list's.
    pub(crate) names: Vec<String>,
    /// The BigQuery dataset holding the relation, for a table or view an effect case made; `None` for the input fixture and a CTE, which the query defines.
    pub(crate) dataset: Option<String>,
    /// Whether `outputs` holds the select list's earlier results, which a later item may name where no column, outer column or clock has the name, as DuckDB reads a lateral alias.
    pub(crate) lateral: bool,
}

/// One relation a block joins: the name that qualifies its columns, and each column with the SQL that reads it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Source {
    /// The alias, or the relation's own name, that qualifies a column; `None` for an unnamed subquery.
    pub(crate) name: Option<String>,
    /// Each column: the name as defined, the DuckDB type, and the BigQuery SQL that reads it.
    pub(crate) columns: Vec<(String, DuckdbType, String)>,
    /// The fields of each STRUCT column, by column name, each with no SQL.
    pub(crate) structs: Vec<(String, Vec<Field>)>,
    /// Columns read under a second name that `*` does not list: a table function's own column name, which its alias replaces.
    pub(crate) hidden: Vec<(String, DuckdbType, String)>,
}

/// A column an enclosing block reads under `qualifier`, which a block reading one relation writes bare, so the subquery's reference names the relation.
fn outer_qualified(
    read: Result<Emitted, String>,
    qualifier: &str,
    block: &Scope,
) -> Result<Emitted, String> {
    let read = read?;
    Ok(match block.sources.is_empty() {
        true => Emitted {
            sql: format!("{}.{}", quoted(qualifier), read.sql),
            ..read
        },
        false => read,
    })
}

impl Source {
    /// Column `name`, compared without case, `None` where the relation has none.
    pub(crate) fn read(&self, name: &str) -> Option<Emitted> {
        let (column, data_type, sql) = self
            .columns
            .iter()
            .chain(&self.hidden)
            .find(|(column, _, _)| column.eq_ignore_ascii_case(name))?;
        let layout = self.structs.iter().find(|(named, _)| named == column);
        let fields = layout.map_or_else(Vec::new, |(_, fields)| {
            fields
                .iter()
                .map(|member| Field {
                    sql: match member.name.is_empty() {
                        true => String::new(),
                        false => format!("{sql}.{}", quoted(&member.name)),
                    },
                    ..member.clone()
                })
                .collect()
        });
        Some(Emitted {
            sql: sql.clone(),
            data_type: *data_type,
            constant: None,
            atomic: true,
            integer_literal: false,
            json_read: None,
            list_null: ListNull::Unknown,
            fields,
        })
    }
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
    /// Keep input references distinct even when a sort key expands a projected expression.
    pub(crate) fn column_sql(&self, column: &str) -> String {
        if self
            .shadowed
            .iter()
            .any(|name| name.eq_ignore_ascii_case(column))
            && let Some(source) = self.alias.as_ref().or(self.relation.as_ref())
        {
            return format!("{}.{}", quoted(source), quoted(column));
        }
        quoted(column)
    }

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
        if !self.sources.is_empty() {
            let mut found: Vec<Emitted> = Vec::new();
            for source in &self.sources {
                found.extend(source.read(name));
            }
            return match found.as_slice() {
                [read] => Ok(read.clone()),
                [] => Err(format!("`{name}` names no column the query reads")),
                _ => Err(format!(
                    "`{name}` names columns of several relations the query joins"
                )),
            };
        }
        let mut found = self
            .columns
            .iter()
            .filter(|(column, _)| column.eq_ignore_ascii_case(name));
        match (found.next(), found.next()) {
            (Some((column, data_type)), None) => Ok(Emitted {
                sql: self.column_sql(column),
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

    /// Whether a lambda parameter or a column of any relation the block reads is named `name`, however many: a name that hides an earlier result.
    pub(crate) fn names_column(&self, name: &str) -> bool {
        self.bound
            .iter()
            .any(|(bound, _)| bound.eq_ignore_ascii_case(name))
            || self
                .sources
                .iter()
                .any(|source| source.read(name).is_some())
            || self
                .columns
                .iter()
                .any(|(column, _)| column.eq_ignore_ascii_case(name))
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
                        false => format!("{}.{}", self.column_sql(column), quoted(&member.name)),
                    },
                    ..member.clone()
                })
                .collect()
        })
    }

    /// `base`, or `base` with the first number that makes it so, naming no column, parameter or alias of this block or one it sits in, whose bare columns a correlated reference writes: an alias that hides nothing the expression reads.
    pub(crate) fn fresh(&self, base: &str) -> String {
        let taken = |name: &str| {
            std::iter::successors(Some(self), |block| block.outer.as_deref())
                .any(|block| block.names(name))
        };
        (0..)
            .map(|number| match number {
                0 => base.to_owned(),
                number => format!("{base}{number}"),
            })
            .find(|name| !taken(name))
            .unwrap_or_default()
    }

    /// Whether `name` names a column, parameter or alias of this block itself.
    fn names(&self, name: &str) -> bool {
        self.columns
            .iter()
            .map(|(column, _)| column.as_str())
            .chain(self.bound.iter().map(|(bound, _)| bound.as_str()))
            .chain(self.aliases.iter().map(String::as_str))
            .any(|other| other.eq_ignore_ascii_case(name))
    }

    /// Column `name` of the relation `qualifier` names in this block, `None` where the block reads no relation of that name.
    pub(crate) fn qualified(&self, qualifier: &str, name: &str) -> Option<Result<Emitted, String>> {
        if !self.sources.is_empty() {
            let source = self.sources.iter().find(|source| {
                source
                    .name
                    .as_ref()
                    .is_some_and(|named| named.eq_ignore_ascii_case(qualifier))
            })?;
            return Some(
                source
                    .read(name)
                    .ok_or_else(|| format!("`{qualifier}` has no column `{name}`")),
            );
        }
        let named = self.alias.as_ref().or(self.relation.as_ref());
        named
            .is_some_and(|named| named.eq_ignore_ascii_case(qualifier))
            .then(|| self.read(name))
    }

    /// Whether the block reads a column called `name`.
    fn holds(&self, name: &str) -> bool {
        match self.sources.is_empty() {
            true => self
                .columns
                .iter()
                .any(|(column, _)| column.eq_ignore_ascii_case(name)),
            false => self
                .sources
                .iter()
                .any(|source| source.read(name).is_some()),
        }
    }

    /// Column `name` of the nearest enclosing block that holds one, read by a correlated reference: under `qualifier` where given, the alias or relation that block reads, so BigQuery resolves it there too; `None` where no enclosing block matches.
    pub(crate) fn outer_read(
        &self,
        qualifier: Option<&str>,
        name: &str,
    ) -> Option<Result<Emitted, String>> {
        let mut outer = self.outer.as_deref();
        while let Some(block) = outer {
            let found = match qualifier {
                Some(qualifier) => block
                    .qualified(qualifier, name)
                    .map(|read| outer_qualified(read, qualifier, block)),
                None => block.holds(name).then(|| block.read(name)),
            };
            if found.is_some() {
                return found;
            }
            outer = block.outer.as_deref();
        }
        None
    }

    /// The BigQuery path that reads relation `name`: its dataset first where it has one, then the name the case created it under, which BigQuery matches by case.
    pub(crate) fn path(&self, name: &str) -> String {
        match &self.dataset {
            Some(dataset) => format!(
                "{}.{}",
                quoted(dataset),
                quoted(self.relation.as_deref().unwrap_or(name))
            ),
            None => quoted(name),
        }
    }

    /// The relation `name` the block may read, the latest of that name: unqualified, a CTE in scope, the input fixture or a table of the default dataset; in schema `schema`, a table or view an effect case made in that dataset.
    pub(crate) fn relation_in(&self, schema: Option<&str>, name: &str) -> Option<&Scope> {
        self.catalog.iter().rev().find(|relation| {
            let reachable = match (schema, relation.dataset.as_deref()) {
                (None, dataset) => dataset.is_none_or(|dataset| dataset == DEFAULT_DATASET),
                (Some(schema), Some(dataset)) => schema.eq_ignore_ascii_case(dataset),
                (Some(_), None) => false,
            };
            reachable
                && relation
                    .relation
                    .as_ref()
                    .is_some_and(|named| named.eq_ignore_ascii_case(name))
        })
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
    /// The numbers the writer's target holds, which bound the constants the conversion keeps.
    pub(crate) limits: Limits,
}

/// The integers and decimals a writer's target holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Limits {
    /// INT64, BigQuery's one integer type, and NUMERIC, 29 digits before the point and 9 after.
    #[default]
    BigQuery,
    /// Int128 and the decimals the ClickHouse writer types itself, which hold every DuckDB integer and decimal constant.
    ClickHouse,
}
