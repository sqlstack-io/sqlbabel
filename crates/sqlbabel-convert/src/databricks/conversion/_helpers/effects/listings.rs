//! `SHOW` and `DESCRIBE` of what an effect case created, each as a DuckDB query returning the rows Databricks returns, under Databricks's column names; a fact DuckDB does not store, such as a comment on a schema or catalog, is the one the case wrote.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::effects::catalog::{
    Catalog, Parameter, Returns, object_name, plain_name,
};
use crate::databricks::conversion::_helpers::effects::schemas::shown_schemas;
use crate::databricks::conversion::_helpers::queries::query::defined_query;
use crate::databricks::conversion::_helpers::support::tree::{
    field, identifier, node_kind, refused, string_literal, understood,
};
use crate::databricks::conversion::constants::{
    COUNT_COLUMN, DDL_RULE, HOME_DATABASE, HOME_SCHEMA, SHOWN_CATALOG_COLUMN,
};
use crate::databricks::conversion::models::DatabricksType;

/// `SHOW` of the schemas, catalogs, tables, views, columns or SQL functions the case created, by what it lists.
pub(crate) fn show(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("show")?;
    match payload
        .get("this")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        "SCHEMAS" | "DATABASES" => shown_schemas(payload, catalog),
        "CATALOGS" => shown_catalogs(payload, catalog),
        "TABLES" => shown_tables(payload, catalog),
        "TABLE EXTENDED" => shown_extended(payload, catalog),
        "CREATE TABLE" => shown_create(payload, catalog),
        "VIEWS" => shown_views(payload, catalog),
        "COLUMNS" => shown_columns(payload, catalog),
        "USER FUNCTIONS" => shown_functions(payload, catalog),
        kind => Err(refused("show", format!("no rule converts SHOW {kind}"))),
    }
}

/// `DESCRIBE` of a catalog, schema, table, query or SQL function the case created, by the object kind it names.
pub(crate) fn describe(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("describe")?;
    match payload
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        "CATALOG" => described_catalog(payload, catalog),
        "" | "TABLE" => described_table(payload, catalog),
        "QUERY" => described_query(payload, (catalog, log)),
        "FUNCTION" => described_function(payload, catalog),
        "SCHEMA" | "DATABASE" => described_schema(payload, catalog),
        kind => Err(refused(
            "describe",
            format!("no rule converts DESCRIBE {kind}"),
        )),
    }
}

/// `SHOW CATALOGS LIKE 'name'` of one plain name the script creates, which matches that catalog alone, compared without case: DuckDB lists its attached database of that name.
fn shown_catalogs(payload: &Value, catalog: &Catalog) -> Result<String, Refusal> {
    let show = understood(payload, "show", &["this", "like", "like_keyword"])?;
    let name = match string_literal(field(show, "like")) {
        Some(pattern) => plain_name(pattern, "show")?,
        None => String::new(),
    };
    if !catalog
        .scripted_catalogs
        .iter()
        .any(|scripted| scripted.eq_ignore_ascii_case(&name))
    {
        return Err(refused(
            "show",
            "no rule converts SHOW CATALOGS but of LIKE one plain name the script creates"
                .to_owned(),
        ));
    }
    Ok(format!(
        "SELECT database_name AS \"{SHOWN_CATALOG_COLUMN}\" FROM duckdb_databases() \
         WHERE lower(database_name) = '{name}' ORDER BY 1"
    ))
}

/// `SHOW TABLES [{IN | FROM} [catalog.]schema] [LIKE 'pattern']` of the schema the session is in or one the case created: DuckDB lists the tables and views of that schema.
fn shown_tables(payload: &Value, catalog: &Catalog) -> Result<String, Refusal> {
    let (place, like) = listed(payload, catalog)?;
    Ok(format!(
        "SELECT table_schema AS \"database\", table_name AS \"tableName\", false AS \"isTemporary\" \
         FROM information_schema.tables WHERE {place}{like} ORDER BY 2"
    ))
}

/// An empty extended listing needs no storage metadata. Check both the script and the live catalog.
fn shown_extended(payload: &Value, catalog: &Catalog) -> Result<String, Refusal> {
    let show = understood(payload, "show", &["this", "like", "like_keyword"])?;
    let name = plain_name(
        string_literal(field(show, "like")).unwrap_or_default(),
        "show",
    )?;
    let reason =
        "SHOW TABLE EXTENDED needs generated identifiers and physical sizes for matching objects";
    if catalog.defines(&name) || catalog.temporary_tables || catalog.position.is_some() {
        return Err(refused("show", reason.to_owned()));
    }
    let columns = if catalog.returning {
        format!(
            "table_schema AS \"database\", table_name AS \"tableName\", false AS \"isTemporary\", CAST(error('{reason}') AS VARCHAR) AS \"information\""
        )
    } else {
        format!("CAST(error('{reason}') AS BIGINT) AS \"{COUNT_COLUMN}\"")
    };
    Ok(format!(
        "SELECT {columns} FROM information_schema.tables \
         WHERE table_catalog = current_database() AND table_schema = current_schema() AND lower(table_name) = '{name}'"
    ))
}

/// A view's DDL embeds the source SELECT, not the SQL DuckDB uses to run it.
fn shown_create(payload: &Value, catalog: &Catalog) -> Result<String, Refusal> {
    let show = understood(payload, "show", &["this", "target"])?;
    let relation = catalog.relation(&object_name(field(show, "target"))?)?;
    if !relation.view {
        return Err(refused(
            "show",
            "SHOW CREATE TABLE includes warehouse defaults absent from the table definition"
                .to_owned(),
        ));
    }
    let (Some(query), [column]) = (&relation.view_source, relation.columns.as_slice()) else {
        return Err(refused(
            "show",
            "SHOW CREATE TABLE needs the original single-column view query".to_owned(),
        ));
    };
    let ddl = format!(
        "CREATE VIEW {HOME_SCHEMA}.{} (\n  {})\nWITH SCHEMA COMPENSATION\nAS {query}\n",
        relation.name, column.name
    );
    Ok(format!(
        "SELECT {} AS \"createtab_stmt\"",
        text_or_null(Some(&ddl))
    ))
}

/// `SHOW VIEWS [{IN | FROM} [catalog.]schema] [LIKE 'pattern']`, as `SHOW TABLES`: DuckDB lists the views of that schema, none of them temporary, materialized or a metric view.
fn shown_views(payload: &Value, catalog: &Catalog) -> Result<String, Refusal> {
    let (place, like) = listed(payload, catalog)?;
    Ok(format!(
        "SELECT table_schema AS \"namespace\", table_name AS \"viewName\", false AS \"isTemporary\", \
         false AS \"isMaterialized\", false AS \"isMetric\" FROM information_schema.tables \
         WHERE table_type = 'VIEW' AND {place}{like} ORDER BY 2"
    ))
}

/// `SHOW COLUMNS {IN | FROM} name` of a table or view the case defined: DuckDB lists its columns in order.
fn shown_columns(payload: &Value, catalog: &Catalog) -> Result<String, Refusal> {
    let show = understood(payload, "show", &["this", "target", "target_keyword"])?;
    let relation = catalog.relation(&object_name(field(show, "target"))?)?;
    Ok(format!(
        "SELECT column_name AS col_name FROM information_schema.columns WHERE {} ORDER BY ordinal_position",
        relation_place(&relation.name)
    ))
}

/// `SHOW USER FUNCTIONS` while the session is in the case's schema: the SQL functions the case created there, each named with its catalog and schema. A temporary function is refused, as no recording shows how Databricks lists one.
fn shown_functions(payload: &Value, catalog: &Catalog) -> Result<String, Refusal> {
    understood(payload, "show", &["this"])?;
    if catalog.position.is_some()
        || catalog
            .functions
            .iter()
            .any(|function| function.temporary || function.name.contains('.'))
    {
        return Err(refused(
            "show",
            "no rule lists a temporary SQL function or one outside the case's schema".to_owned(),
        ));
    }
    let mut names: Vec<String> = catalog
        .functions
        .iter()
        .map(|function| format!("('{HOME_DATABASE}.{HOME_SCHEMA}.{}')", function.name))
        .collect();
    names.sort();
    Ok(match names.is_empty() {
        true => "SELECT CAST(NULL AS VARCHAR) AS \"function\" WHERE false".to_owned(),
        false => format!(
            "SELECT \"function\" FROM (VALUES {}) AS listed(\"function\") ORDER BY 1",
            names.join(", ")
        ),
    })
}

/// `DESCRIBE [TABLE] name` of an unpartitioned table the case created: each column's name, its type as Databricks writes it, and the comment the case gave it.
fn described_table(payload: &Value, catalog: &Catalog) -> Result<String, Refusal> {
    let describe = understood(payload, "describe", &["kind", "target"])?;
    let relation = catalog.table(&object_name(field(describe, "target"))?, "describe")?;
    if !relation.layout.is_empty() {
        return Err(refused(
            "describe",
            "no rule shows the partition rows Databricks adds for a partitioned or clustered table"
                .to_owned(),
        ));
    }
    let mut rows: Vec<String> = Vec::with_capacity(relation.columns.len());
    for (position, column) in relation.columns.iter().enumerate() {
        rows.push(format!(
            "({}, '{}', '{}', {})",
            position + 1,
            column.name,
            described_type(column.data_type)?,
            text_or_null(column.comment.as_deref())
        ));
    }
    Ok(format!(
        "SELECT col_name, data_type, comment FROM (VALUES {}) AS described(position, col_name, data_type, comment) ORDER BY position",
        rows.join(", ")
    ))
}

/// `DESCRIBE QUERY query` of a query over what the case defined: each result column's name and type as Databricks writes it, with no comment or metadata. The query is converted, never run.
fn described_query(
    payload: &Value,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let describe = understood(payload, "describe", &["kind", "target"])?;
    let (_, columns) = defined_query(field(describe, "target"), log, &catalog.readable())?;
    let mut rows: Vec<String> = Vec::with_capacity(columns.len());
    for (position, (name, data_type)) in columns.iter().enumerate() {
        plain_name(name, "describe")?;
        rows.push(format!(
            "({}, '{name}', '{}')",
            position + 1,
            described_type(*data_type)?
        ));
    }
    Ok(format!(
        "SELECT col_name, data_type, CAST(NULL AS VARCHAR) AS comment, CAST(NULL AS VARCHAR) AS metadata \
         FROM (VALUES {}) AS described(position, col_name, data_type) ORDER BY position",
        rows.join(", ")
    ))
}

/// `DESCRIBE FUNCTION name` of a lasting scalar SQL function the case created in its schema with one parameter and no default: its qualified name, kind, parameter and return type, one line a row, as Databricks writes them.
fn described_function(payload: &Value, catalog: &Catalog) -> Result<String, Refusal> {
    let describe = understood(payload, "describe", &["kind", "target"])?;
    let name = object_name(field(describe, "target"))?;
    let Some(function) = catalog.function(&name).filter(|function| {
        !function.temporary && !function.name.contains('.') && catalog.position.is_none()
    }) else {
        return Err(refused(
            "describe",
            format!(
                "no rule describes `{name}`: only a lasting SQL function the case created in its schema"
            ),
        ));
    };
    let (
        [
            Parameter {
                name: parameter,
                data_type,
                default: None,
                ..
            },
        ],
        Returns::Value(returned, _),
    ) = (function.parameters.as_slice(), &function.returns)
    else {
        return Err(refused(
            "describe",
            "no rule shows how Databricks describes a function of other than one parameter without a default, returning one value"
                .to_owned(),
        ));
    };
    let lines = [
        format!("Function: {HOME_DATABASE}.{HOME_SCHEMA}.{}", function.name),
        "Type:     SCALAR".to_owned(),
        format!("Input:    {parameter} {}", data_type.name()),
        format!("Returns:  {}", returned.name()),
    ];
    let rows: Vec<String> = lines
        .iter()
        .enumerate()
        .map(|(position, line)| format!("({}, {})", position + 1, text_or_null(Some(line))))
        .collect();
    Ok(format!(
        "SELECT function_desc FROM (VALUES {}) AS described(position, function_desc) ORDER BY position",
        rows.join(", ")
    ))
}

/// `DESCRIBE {SCHEMA | DATABASE} name` of a schema the case created in the catalog the session is in: its catalog and name as DuckDB lists them, the comment the case gave it or an empty one, and its location and owner, which a receipt writes as `<location>` and `<owner>`.
fn described_schema(payload: &Value, catalog: &Catalog) -> Result<String, Refusal> {
    let describe = understood(payload, "describe", &["kind", "target", "short_form"])?;
    let name = match node_kind(field(describe, "target")) {
        Some(("identifier", target)) => plain_name(&identifier(target)?, "describe")?,
        _ => String::new(),
    };
    let owner = catalog
        .position
        .as_ref()
        .and_then(|position| position.catalog.clone());
    let key = match &owner {
        Some(owner) => format!("{owner}.{name}"),
        None => name.clone(),
    };
    let Some(schema) = catalog.schema(&key) else {
        return Err(refused(
            "describe",
            format!("this script doesn't create the schema `{key}`"),
        ));
    };
    let database = owner.unwrap_or_else(|| HOME_DATABASE.to_owned());
    Ok(format!(
        "SELECT database_description_item, database_description_value FROM (VALUES \
         (1, 'Catalog Name', (SELECT database_name FROM duckdb_databases() WHERE database_name = '{database}')), \
         (2, 'Namespace Name', (SELECT schema_name FROM duckdb_schemas() WHERE database_name = '{database}' AND schema_name = '{name}')), \
         (3, 'Comment', {}), (4, 'Location', ''), (5, 'Owner', current_user)) \
         AS facts(position, database_description_item, database_description_value) ORDER BY position",
        text_or_null(Some(schema.comment.as_deref().unwrap_or_default()))
    ))
}

/// Where a listing of tables or views reads, and the condition its pattern adds: `[{IN | FROM} [catalog.]schema] [LIKE 'pattern']` of the schema the session is in or one the case created. A pattern is plain names and `*` wildcards, alternatives split by `|`, matched without case. A case with a temporary table is refused, as no recording shows where Databricks lists one.
fn listed(payload: &Value, catalog: &Catalog) -> Result<(String, String), Refusal> {
    let show = understood(
        payload,
        "show",
        &[
            "this",
            "like",
            "like_keyword",
            "scope",
            "scope_kind",
            "scope_keyword",
        ],
    )?;
    if catalog.temporary_tables {
        return Err(refused(
            "show",
            "no recording shows where Databricks lists a temporary table".to_owned(),
        ));
    }
    let place = match field(show, "scope") {
        Value::Null => {
            "table_catalog = current_database() AND table_schema = current_schema()".to_owned()
        }
        scope => {
            let (owner, schema) = scope_name(scope)?;
            let owner = owner.or_else(|| {
                catalog
                    .position
                    .as_ref()
                    .and_then(|position| position.catalog.clone())
            });
            let key = match &owner {
                Some(owner) => format!("{owner}.{schema}"),
                None => schema.clone(),
            };
            if catalog.schema(&key).is_none() {
                return Err(refused(
                    "show",
                    format!("this script doesn't create the schema `{key}`"),
                ));
            }
            let database = match owner {
                Some(owner) => format!("'{owner}'"),
                None => "current_database()".to_owned(),
            };
            format!("table_catalog = {database} AND table_schema = '{schema}'")
        }
    };
    let like = match field(show, "like") {
        Value::Null => String::new(),
        pattern => format!(
            " AND regexp_full_match(lower(table_name), '({})')",
            table_pattern(pattern)?
        ),
    };
    Ok((place, like))
}

/// The DuckDB condition naming the relation the catalog holds as `name`: a plain name of the case's schema, `schema.name` in the case's catalog, or `catalog.schema.name`.
fn relation_place(name: &str) -> String {
    let parts: Vec<&str> = name.split('.').collect();
    let (database, schema, table) = match parts.as_slice() {
        [database, schema, table] => (*database, *schema, *table),
        [schema, table] => (HOME_DATABASE, *schema, *table),
        _ => (HOME_DATABASE, HOME_SCHEMA, name),
    };
    format!("table_catalog = '{database}' AND table_schema = '{schema}' AND table_name = '{table}'")
}

/// A type as Databricks's DESCRIBE writes it, lower case, for the scalar types whose names both engines' recordings show alike.
fn described_type(data_type: DatabricksType) -> Result<String, Refusal> {
    use DatabricksType as T;
    match data_type {
        T::Boolean
        | T::TinyInt
        | T::SmallInt
        | T::Int
        | T::BigInt
        | T::Float
        | T::Double
        | T::Decimal { .. }
        | T::String
        | T::Binary
        | T::Date
        | T::Timestamp
        | T::TimestampNtz => Ok(data_type.name().to_ascii_lowercase()),
        other => Err(refused(
            "describe",
            format!(
                "no rule shows how Databricks describes a {} column",
                other.name()
            ),
        )),
    }
}

/// `text` as a DuckDB string literal, or a NULL string.
fn text_or_null(text: Option<&str>) -> String {
    match text {
        Some(text) => format!("'{}'", text.replace('\'', "''")),
        None => "CAST(NULL AS VARCHAR)".to_owned(),
    }
}

/// `DESCRIBE CATALOG name` of a catalog the case created with a comment: its name as DuckDB lists it, the comment the case wrote, its owner, which a receipt writes as `<owner>`, and its type.
fn described_catalog(payload: &Value, catalog: &Catalog) -> Result<String, Refusal> {
    let describe = understood(payload, "describe", &["kind", "target", "short_form"])?;
    let name = match node_kind(field(describe, "target")) {
        Some(("identifier", target)) => plain_name(&identifier(target)?, "describe")?,
        _ => String::new(),
    };
    let Some(comment) = catalog
        .case_catalog(&name)
        .and_then(|described| described.comment.clone())
    else {
        return Err(refused(
            "describe",
            "no rule converts DESCRIBE CATALOG but of a catalog the case created with a comment"
                .to_owned(),
        ));
    };
    Ok(format!(
        "SELECT info_name, info_value FROM (VALUES \
         (1, 'Catalog Name', (SELECT database_name FROM duckdb_databases() WHERE database_name = '{name}')), \
         (2, 'Comment', '{}'), (3, 'Owner', current_user), (4, 'Catalog Type', 'Regular')) \
         AS facts(position, info_name, info_value) ORDER BY position",
        comment.replace('\'', "''")
    ))
}

/// The catalog and schema a `SHOW ... IN` scope names: `schema` or `catalog.schema`, each a plain name.
fn scope_name(scope: &Value) -> Result<(Option<String>, String), Refusal> {
    match node_kind(scope) {
        Some(("identifier", name)) => Ok((None, plain_name(&identifier(name)?, "show")?)),
        Some(("dot", dot)) => {
            let owner = match node_kind(dot.get("this").unwrap_or(&Value::Null)) {
                Some(("identifier", name)) => identifier(name)?,
                _ => String::new(),
            };
            Ok((
                Some(plain_name(&owner, "show")?),
                plain_name(
                    &identifier(dot.get("field").unwrap_or(&Value::Null))?,
                    "show",
                )?,
            ))
        }
        _ => Err(refused(
            "show",
            "no rule converts this SHOW scope".to_owned(),
        )),
    }
}

/// A `SHOW TABLES` pattern as a regular expression: lower-case letters, digits and `*` wildcards, alternatives split by `|`.
pub(crate) fn table_pattern(pattern: &Value) -> Result<String, Refusal> {
    let text = string_literal(pattern).unwrap_or_default();
    let plain = !text.is_empty()
        && text.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"*|".contains(&byte)
        });
    match plain {
        true => Ok(text.replace('*', ".*")),
        false => Err(refused(
            "show",
            format!("no rule converts the pattern `{text}`: only plain names, `*` and `|`"),
        )),
    }
}
