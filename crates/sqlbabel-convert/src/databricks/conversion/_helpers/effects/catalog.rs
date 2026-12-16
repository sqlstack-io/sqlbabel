//! What an effect case's statements have defined so far: its tables, views and session variables, and how a value is stored in a column of one.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::operators::as_type;
use crate::databricks::conversion::_helpers::support::scope::{Columns, Scope, Site};
use crate::databricks::conversion::_helpers::support::tree::{
    field, identifier, node_kind, quoted, refused, understood,
};
use crate::databricks::conversion::_helpers::support::typing::wider_integer;
use crate::databricks::conversion::constants::MAX_EFFECT_NAME_BYTES;
use crate::databricks::conversion::models::{DatabricksType, Emitted, Literal, SearchPath};

/// A parsed effect statement and the original SQL its spans index.
pub(crate) type Statement<'a> = (Expression, &'a str);

/// One column of a table the case defined.
#[derive(Clone, Debug)]
pub(crate) struct Column {
    /// The name, lower case.
    pub(crate) name: String,
    /// The Databricks type.
    pub(crate) data_type: DatabricksType,
    /// Whether the column is `NOT NULL`.
    pub(crate) not_null: bool,
    /// The default as DuckDB SQL of the column's type, when it has one.
    pub(crate) default: Option<String>,
    /// Whether the default reads times only as recorded under a session zone other than UTC, or has none.
    pub(crate) default_zoned: bool,
    /// The comment it was defined with, which DuckDB is not told and only `DESCRIBE TABLE` reads.
    pub(crate) comment: Option<String>,
}

/// A primary key: its constraint's name and its columns in order.
pub(crate) type PrimaryKey = (String, Vec<String>);

/// A table or view the case defined, and the table features that decide which statements Databricks accepts on it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Relation {
    /// The name, lower case.
    pub(crate) name: String,
    /// The columns, in order.
    pub(crate) columns: Vec<Column>,
    /// Whether it is a view.
    pub(crate) view: bool,
    /// Original SELECT text for a view whose definition SHOW CREATE TABLE can reproduce.
    pub(crate) view_source: Option<String>,
    /// Whether its columns may have defaults: `delta.feature.allowColumnDefaults` is supported.
    pub(crate) defaults: bool,
    /// Whether it commits through the catalog, so a transaction may write it: `delta.feature.catalogManaged` is supported.
    pub(crate) catalog_managed: bool,
    /// Whether its columns may be dropped and renamed: `delta.columnMapping.mode` is `name`.
    pub(crate) column_mapping: bool,
    /// Its informational primary key's name and columns, when it has one.
    pub(crate) primary_key: Option<PrimaryKey>,
    /// Its partition or clustering columns, which Databricks does not let a table drop.
    pub(crate) layout: Vec<String>,
    /// Whether `layout` holds partition columns, which a partition spec names, rather than clustering ones.
    pub(crate) partitioned: bool,
    /// Whether it is a shallow clone, which Unity Catalog neither clones shallowly nor replaces.
    pub(crate) shallow_clone: bool,
    /// Whether it is a temporary table, which only `DROP TEMPORARY TABLE` drops.
    pub(crate) temporary: bool,
    /// Whether it is a materialized view, held as a DuckDB table of the rows its query returned when created.
    pub(crate) materialized: bool,
    /// Whether the materialized view is a streaming table, held as the rows its first build read from its streams.
    pub(crate) streaming: bool,
    /// Whether the materialized view has a refresh schedule.
    pub(crate) scheduled: bool,
    /// The materialized view's query as DuckDB SQL, which a refresh runs again.
    pub(crate) materialized_query: String,
    /// Each masked column and the SQL function its `SET MASK` named, whose value every read of the column returns.
    pub(crate) masks: Vec<(String, String)>,
}

/// A session variable the case declared: its name, type and default as DuckDB SQL of that type.
#[derive(Clone, Debug)]
pub(crate) struct Variable {
    pub(crate) name: String,
    pub(crate) data_type: DatabricksType,
    pub(crate) default: String,
    /// Whether the default reads times only as recorded under a session zone other than UTC.
    pub(crate) default_zoned: bool,
}

/// A schema the case created, and whether the STRING columns of tables created in it from now on take UTF8_LCASE.
#[derive(Clone, Debug)]
pub(crate) struct Schema {
    /// The name, lower case: `catalog.name` in a catalog the case created.
    pub(crate) name: String,
    /// Whether its default collation is UTF8_LCASE; otherwise UTF8_BINARY.
    pub(crate) lower_case: bool,
    /// The comment it was created with, which DuckDB does not store.
    pub(crate) comment: Option<String>,
}

/// A catalog the case created, and the comment it was created with, which DuckDB does not store.
#[derive(Clone, Debug)]
pub(crate) struct CaseCatalog {
    /// The name, lower case.
    pub(crate) name: String,
    pub(crate) comment: Option<String>,
}

/// Where `USE` moved the session: a schema the case created, in the case's catalog or one the case created.
#[derive(Clone, Debug)]
pub(crate) struct Position {
    /// The catalog the case created, or `None` for the case's own.
    pub(crate) catalog: Option<String>,
    /// The schema's name in that catalog.
    pub(crate) schema: String,
}

impl Position {
    /// The schema's name as `Catalog::schemas` holds it.
    pub(crate) fn schema_key(&self) -> String {
        match &self.catalog {
            Some(catalog) => format!("{catalog}.{}", self.schema),
            None => self.schema.clone(),
        }
    }
}

/// One parameter of a SQL function the case created.
#[derive(Clone, Debug)]
pub(crate) struct Parameter {
    /// The name, as written.
    pub(crate) name: String,
    /// The Databricks type.
    pub(crate) data_type: DatabricksType,
    /// The type's tree, which a call casts its argument to.
    pub(crate) type_node: Value,
    /// The default's tree, when it has one.
    pub(crate) default: Option<Value>,
}

/// What a SQL function returns: one value of a type, given by its tree, or a table of named, typed columns.
#[derive(Clone, Debug)]
pub(crate) enum Returns {
    Value(DatabricksType, Value),
    Table(Vec<(String, DatabricksType, Value)>),
}

/// A SQL function the case created, whose calls convert to its body with the arguments in place.
#[derive(Clone, Debug)]
pub(crate) struct Function {
    /// The name, lower case.
    pub(crate) name: String,
    pub(crate) parameters: Vec<Parameter>,
    pub(crate) returns: Returns,
    /// The body's tree: an expression, or a query for a table function.
    pub(crate) body: Value,
    /// Whether it is a temporary function, which `DROP TEMPORARY FUNCTION` drops.
    pub(crate) temporary: bool,
}

/// The tables, views, variables, schemas and SQL functions an effect case's setup and statements defined, and whether a transaction is open.
#[derive(Clone, Debug, Default)]
pub(crate) struct Catalog {
    pub(crate) relations: Vec<Relation>,
    pub(crate) variables: Vec<Variable>,
    pub(crate) schemas: Vec<Schema>,
    pub(crate) functions: Vec<Function>,
    /// Whether `BEGIN TRANSACTION` opened a transaction not yet committed or rolled back.
    pub(crate) in_transaction: bool,
    /// The session time zone the script last set, `None` while it keeps the zone the session starts in.
    pub(crate) zone: Option<String>,
    /// The key of the SET that set `zone`, `SET TIME ZONE` or `SET TIMEZONE =`, which a refusal of a time read under it names.
    pub(crate) zone_key: Option<&'static str>,
    /// Whether each statement under test returns the rows Databricks returns for it, which a case recording them compares.
    pub(crate) returning: bool,
    /// Whether the case created a temporary table, which DuckDB lists among the tables a probe reads.
    pub(crate) temporary_tables: bool,
    /// The schemas the script creates anywhere, setup included, which `SHOW SCHEMAS LIKE` may name before they exist.
    pub(crate) scripted_schemas: Vec<String>,
    /// The catalogs the case created and has not dropped.
    pub(crate) catalogs: Vec<CaseCatalog>,
    /// The volumes the case created in its schema and has not dropped, by plain name.
    pub(crate) volumes: Vec<String>,
    /// The catalogs the script creates anywhere, setup included, which `SHOW CATALOGS LIKE` may name before they exist.
    pub(crate) scripted_catalogs: Vec<String>,
    /// Where `USE` moved the session, `None` while it stays in the case's schema.
    pub(crate) position: Option<Position>,
    /// Whether `SET COLLATION UTF8_LCASE` made the session compare string literals by their lower case.
    pub(crate) lower_case_session: bool,
    /// The settings a SET changed that change how Databricks evaluates later statements, not yet reset, each with the key of its SET.
    pub(crate) unreset: Vec<(String, &'static str)>,
    /// Whether the last SET of ANSI mode gave it the literal FALSE, under which the rule for statements without ANSI mode applies.
    pub(crate) ansi_off: bool,
    /// The last time parser policy, active only while the setting is unreset.
    pub(crate) parser_policy: Option<String>,
    /// The query tags the session set, by key, in the order set.
    pub(crate) query_tags: Vec<(String, String)>,
    /// The search path `SET PATH` last set, with the key of its SET, `None` while the session keeps the default path.
    pub(crate) path: Option<(SearchPath, &'static str)>,
    /// The tables whose CREATE Databricks rejected, so a later INSERT naming one fails as of a missing table.
    pub(crate) rejected_tables: Vec<String>,
    /// Each materialized view the case created and a table or view its query reads.
    pub(crate) materialized_sources: Vec<(String, String)>,
    /// The materialized views a statement wrote a table of since their last refresh, which no rule reads until refreshed.
    pub(crate) stale_views: Vec<String>,
    /// The key of the first informational foreign key the case defined, after which only statements that leave its tables' keys alone convert.
    pub(crate) foreign_key: Option<&'static str>,
}

impl Catalog {
    /// `name` as the relations are held: where `USE` moved the session, a name without a catalog is qualified by where it moved to, as Databricks resolves it; otherwise unchanged.
    pub(crate) fn resolved(&self, name: &str) -> String {
        let Some(position) = &self.position else {
            return name.to_owned();
        };
        match (name.matches('.').count(), &position.catalog) {
            (0, _) => format!("{}.{name}", position.schema_key()),
            (1, Some(catalog)) => format!("{catalog}.{name}"),
            _ => name.to_owned(),
        }
    }

    /// The catalog the case created called `name`, compared without case.
    pub(crate) fn case_catalog(&self, name: &str) -> Option<&CaseCatalog> {
        self.catalogs
            .iter()
            .find(|catalog| catalog.name.eq_ignore_ascii_case(name))
    }

    /// The relation called `name`, compared without case as Databricks does.
    pub(crate) fn relation(&self, name: &str) -> Result<&Relation, Refusal> {
        let name = self.resolved(name);
        let name = name.as_str();
        self.relations
            .iter()
            .find(|relation| relation.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| {
                refused(
                    "table",
                    format!("this script doesn't define the table or view `{name}`"),
                )
            })
    }

    /// The relation called `name`, to change.
    pub(crate) fn relation_mut(&mut self, name: &str) -> Result<&mut Relation, Refusal> {
        let name = self.resolved(name);
        let name = name.as_str();
        self.relations
            .iter_mut()
            .find(|relation| relation.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| {
                refused(
                    "table",
                    format!("this script doesn't define the table or view `{name}`"),
                )
            })
    }

    /// The table called `name`; a view is refused, which no rule writes to or alters as a table.
    pub(crate) fn table(&self, name: &str, kind: &str) -> Result<&Relation, Refusal> {
        let relation = self.relation(name)?;
        match relation.view || relation.materialized {
            true => Err(refused(
                kind,
                format!("`{name}` is a view, which no rule changes as a table"),
            )),
            false => Ok(relation),
        }
    }

    /// Refuses the temporary table `name` where `kind` would change or read it as more than rows: no recording shows Databricks doing so.
    pub(crate) fn lasting(&self, name: &str, kind: &str) -> Result<(), Refusal> {
        match self.relation(name).is_ok_and(|relation| relation.temporary) {
            true => Err(refused(
                kind,
                format!(
                    "`{name}` is a temporary table, which no recording shows this statement changing"
                ),
            )),
            false => Ok(()),
        }
    }

    /// Whether `query` reads a temporary table the case created by its unqualified name.
    pub(crate) fn reads_temporary(&self, query: &Value) -> bool {
        match query {
            Value::Object(fields) => {
                let read = match node_kind(query) {
                    Some(("table", table)) if table.get("schema").is_none_or(Value::is_null) => {
                        identifier(table.get("name").unwrap_or(&Value::Null)).is_ok_and(|name| {
                            self.relation(&name)
                                .is_ok_and(|relation| relation.temporary)
                        })
                    }
                    _ => false,
                };
                read || fields.values().any(|value| self.reads_temporary(value))
            }
            Value::Array(items) => items.iter().any(|item| self.reads_temporary(item)),
            _ => false,
        }
    }

    /// Whether `name` names a relation the case defined.
    pub(crate) fn defines(&self, name: &str) -> bool {
        let name = self.resolved(name);
        let name = name.as_str();
        self.relations
            .iter()
            .any(|relation| relation.name.eq_ignore_ascii_case(name))
    }

    /// Refuses `name` for a table or view where a volume the case created has it, as no recording shows whether Unity Catalog lets a volume and a table or view share a name.
    pub(crate) fn unvolumed(&self, name: &str, kind: &str) -> Result<(), Refusal> {
        let name = self.resolved(name);
        match self
            .volumes
            .iter()
            .any(|volume| volume.eq_ignore_ascii_case(&name))
        {
            true => Err(refused(
                kind,
                format!(
                    "`{name}` names a volume, and no recording shows whether Databricks lets a table or view share its name"
                ),
            )),
            false => Ok(()),
        }
    }

    /// Refuses where a view exists that `kind` could change the reading of: Databricks binds a view's columns when it is created, DuckDB when it is read.
    pub(crate) fn unviewed(&self, kind: &str, except: Option<&str>) -> Result<(), Refusal> {
        let viewed = self.relations.iter().any(|relation| {
            relation.view && except.is_none_or(|except| !relation.name.eq_ignore_ascii_case(except))
        });
        match viewed {
            true => Err(refused(
                kind,
                "a view may read the table, which Databricks binds when the view is created and DuckDB when it is read"
                    .to_owned(),
            )),
            false => Ok(()),
        }
    }

    /// Refuses DDL inside an open transaction, which Databricks does not run.
    pub(crate) fn outside_transaction(&self, kind: &str) -> Result<(), Refusal> {
        match self.in_transaction {
            true => Err(refused(
                kind,
                "Databricks runs no DDL or session statement inside a transaction".to_owned(),
            )),
            false => Ok(()),
        }
    }

    /// Refuses a write to `relation` inside a transaction unless it commits through the catalog, which Databricks requires.
    pub(crate) fn writable(&self, relation: &Relation, kind: &str) -> Result<(), Refusal> {
        match self.in_transaction && !relation.catalog_managed {
            true => Err(refused(
                kind,
                format!(
                    "`{}` does not commit through the catalog, so Databricks writes it in no transaction",
                    relation.name
                ),
            )),
            false => Ok(()),
        }
    }

    /// The tables and views by name, columns and whether each is a view, as a query reads them.
    pub(crate) fn readable(&self) -> Vec<(String, Columns, bool)> {
        self.relations
            .iter()
            .map(|relation| (relation.name.clone(), relation.columns(), relation.view))
            .collect()
    }

    /// The schema called `name`, compared without case.
    pub(crate) fn schema(&self, name: &str) -> Option<&Schema> {
        self.schemas
            .iter()
            .find(|schema| schema.name.eq_ignore_ascii_case(name))
    }

    /// Whether a column mask names the SQL function `name`, compared without case.
    pub(crate) fn masking(&self, name: &str) -> bool {
        self.relations
            .iter()
            .flat_map(|relation| &relation.masks)
            .any(|(_, function)| function.eq_ignore_ascii_case(name))
    }

    /// The table or view called `name`, compared without case, when it has a column mask.
    pub(crate) fn masked(&self, name: &str) -> Option<&Relation> {
        let name = self.resolved(name);
        self.relations.iter().find(|relation| {
            relation.name.eq_ignore_ascii_case(&name) && !relation.masks.is_empty()
        })
    }

    /// The SQL function called `name`, compared without case.
    pub(crate) fn function(&self, name: &str) -> Option<&Function> {
        self.functions
            .iter()
            .find(|function| function.name.eq_ignore_ascii_case(name))
    }

    /// The variable called `name`, compared without case.
    pub(crate) fn variable(&self, name: &str) -> Option<&Variable> {
        self.variables
            .iter()
            .find(|variable| variable.name.eq_ignore_ascii_case(name))
    }

    /// The scope a value outside any table reads: the declared variables, each as DuckDB reads it.
    pub(crate) fn variable_scope(&self) -> Scope {
        let visible: Vec<(String, Emitted)> = self
            .variables
            .iter()
            .map(|variable| {
                let emitted = Emitted {
                    sql: format!(
                        "CAST(getvariable('{}') AS {})",
                        variable.name,
                        variable.data_type.duckdb_name()
                    ),
                    data_type: variable.data_type,
                    literal: None,
                    srid: None,
                };
                (variable.name.clone(), emitted)
            })
            .collect();
        Scope {
            visible,
            ..Scope::default()
        }
    }
}

impl Relation {
    /// The columns by name and type.
    pub(crate) fn columns(&self) -> Columns {
        self.columns
            .iter()
            .map(|column| (column.name.clone(), column.data_type))
            .collect()
    }

    /// Whether a column is called `name`, compared without case.
    pub(crate) fn has_column(&self, name: &str) -> bool {
        self.columns
            .iter()
            .any(|column| column.name.eq_ignore_ascii_case(name))
    }

    /// The SQL function masking the column called `name`, compared without case, `None` when it has no mask.
    pub(crate) fn mask(&self, name: &str) -> Option<&str> {
        self.masks
            .iter()
            .find(|(column, _)| column.eq_ignore_ascii_case(name))
            .map(|(_, function)| function.as_str())
    }

    /// The column called `name`, compared without case.
    pub(crate) fn column(&self, name: &str) -> Result<&Column, Refusal> {
        self.columns
            .iter()
            .find(|column| column.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| {
                refused(
                    "column",
                    format!("`{name}` is no column of `{}`", self.name),
                )
            })
    }
}

/// The name of a table, view or variable as a lower-case plain name, which Databricks and DuckDB both list as written; a qualified or other name is refused.
pub(crate) fn plain_name(name: &str, kind: &str) -> Result<String, Refusal> {
    let mut bytes = name.bytes();
    let plain = name.len() <= MAX_EFFECT_NAME_BYTES
        && bytes
            .next()
            .is_some_and(|first| first.is_ascii_lowercase() || first == b'_')
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
    match plain {
        true => Ok(name.to_owned()),
        false => Err(refused(
            kind,
            format!("`{name}` is no lower-case plain name, which both engines list alike"),
        )),
    }
}

/// The name of a table node `{"table": {"name": ...}}` or a bare name node: a plain name, or `schema.name` of two plain names when a schema qualifies it.
pub(crate) fn object_name(node: &Value) -> Result<String, Refusal> {
    let node = match node_kind(node) {
        Some(("table", payload)) => payload,
        _ => node,
    };
    let table = understood(
        node,
        "table",
        &["name", "schema", "alias", "alias_explicit_as"],
    )?;
    let name = plain_name(&identifier(field(table, "name"))?, "table")?;
    match field(table, "schema") {
        Value::Null => Ok(name),
        schema => Ok(format!(
            "{}.{name}",
            plain_name(&identifier(schema)?, "table")?
        )),
    }
}

/// A relation's name as DuckDB writes it: each part of `schema.name` quoted.
pub(crate) fn relation_sql(name: &str) -> String {
    let parts: Vec<String> = name.split('.').map(quoted).collect();
    parts.join(".")
}

/// Refuses a schema-qualified name where no rule places the object in its schema.
pub(crate) fn unqualified(name: &str, kind: &str) -> Result<(), Refusal> {
    match name.contains('.') {
        true => Err(refused(
            kind,
            format!("no rule converts `{name}`, an object of another schema, here"),
        )),
        false => Ok(()),
    }
}

/// Whether Databricks stores `value` in a column of `target` as DuckDB does: the same type, a narrower integer, an integer in a decimal or DOUBLE it fits, an unsigned integer literal whose digits fit, or NULL.
pub(crate) fn storable(value: &Emitted, target: DatabricksType) -> bool {
    use DatabricksType as T;
    let literal_digits: Option<usize> = match &value.literal {
        Some(Literal::Number(text)) if text.bytes().all(|byte| byte.is_ascii_digit()) => {
            Some(text.trim_start_matches('0').len())
        }
        _ => None,
    };
    match (value.data_type, target, literal_digits) {
        (T::Null, _, _) => true,
        (from, to, Some(digits)) if from.is_integral() && to.is_numeric() => {
            widens(from, to)
                || match to {
                    T::Decimal { precision, scale } => digits <= usize::from(precision - scale),
                    T::Double => true,
                    to => to
                        .integer_digits()
                        .is_some_and(|limit| digits < usize::from(limit)),
                }
        }
        (from, to, _) => widens(from, to),
    }
}

/// Whether Databricks stores every value of `from` in a column of `to` as DuckDB does.
fn widens(from: DatabricksType, to: DatabricksType) -> bool {
    use DatabricksType as T;
    match (from, to) {
        (from, to) if from == to => true,
        (T::String, T::LowerCaseString) | (T::LowerCaseString, T::String) => true,
        (from, to) if from.is_integral() && to.is_integral() => wider_integer(from, to) == Some(to),
        (from, T::Double) => from.is_integral(),
        (
            from,
            T::Decimal {
                precision, scale, ..
            },
        ) if from.is_integral() => from
            .integer_digits()
            .is_some_and(|digits| digits <= precision.saturating_sub(scale)),
        (
            T::Decimal {
                precision: from_precision,
                scale: from_scale,
            },
            T::Decimal { precision, scale },
        ) => from_scale <= scale && from_precision - from_scale <= precision - scale,
        _ => false,
    }
}

/// The DuckDB SQL storing `value` in a column of `target`, where [`storable`] holds; any other value is refused, as Databricks casts it by rules DuckDB does not share.
pub(crate) fn stored(value: &Emitted, target: DatabricksType) -> Result<String, Refusal> {
    use DatabricksType as T;
    match storable(value, target) {
        true => Ok(match value.data_type {
            T::Null => format!("CAST(NULL AS {})", target.duckdb_name()),
            _ => as_type(value, target),
        }),
        false => Err(refused(
            "insert",
            format!(
                "no rule stores a {} in a {} column as Databricks does",
                value.data_type.name(),
                target.name()
            ),
        )),
    }
}

/// One value the case writes outside any table, such as a VALUES cell or a default, read with the declared variables in scope.
pub(crate) fn value(
    node: &Value,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<Emitted, Refusal> {
    let scope = catalog.variable_scope();
    expression(node, row_site(&scope, log))
}

/// A site reading one row of `scope`, where no aggregate or window may appear.
pub(crate) fn row_site<'a>(scope: &'a Scope, log: &'a ProvenanceLog) -> Site<'a> {
    Site {
        log,
        scope,
        aggregates: false,
        outputs: false,
        windows: false,
        order_free: false,
    }
}
