//! Data models of expressions schema objects.

use crate::expressions::names::models::Literal;
use serde::Deserialize;
use serde::Serialize;

use crate::expressions::columns::models::AlterColumnAction;
use crate::expressions::columns::models::ColumnDef;
use crate::expressions::columns::models::TableConstraint;
use crate::expressions::names::models::Identifier;
use crate::expressions::names::models::TableRef;
use crate::expressions::schema_objects::_helpers::serde_defaults::default_true;
use crate::expressions::schema_objects::_helpers::serde_defaults::is_true;
use crate::expressions::statements::models::Schema;
use crate::expressions::tables::models::OnCluster;
use crate::expressions::tables::models::RefreshTriggerProperty;
use crate::expressions::tables::models::UniqueKeyProperty;
use crate::expressions::tree::models::Expression;
use crate::expressions::types::models::DataType;
use crate::expressions::types::models::StructField;
use crate::tokens::models::SourceSpan;

/// View column definition with optional COMMENT and OPTIONS (BigQuery)
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewColumn {
    pub name: Identifier,
    pub comment: Option<String>,
    /// Databricks: the comment as written when it was a raw string or adjacent strings
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment_written: Option<Literal>,
    /// BigQuery: OPTIONS (key=value, ...) on column
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Expression>,
}

impl ViewColumn {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            comment_written: None,
            name: Identifier::new(name),
            comment: None,
            options: Vec::new(),
        }
    }

    pub fn with_comment(name: impl Into<String>, comment: impl Into<String>) -> Self {
        Self {
            comment_written: None,
            name: Identifier::new(name),
            comment: Some(comment.into()),
            options: Vec::new(),
        }
    }
}

/// CREATE VIEW statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateView {
    pub name: TableRef,
    pub columns: Vec<ViewColumn>,
    pub query: Expression,
    pub or_replace: bool,
    /// TSQL: CREATE OR ALTER
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub or_alter: bool,
    pub if_not_exists: bool,
    pub materialized: bool,
    pub temporary: bool,
    /// Snowflake: SECURE VIEW
    #[serde(default)]
    pub secure: bool,
    /// MySQL: ALGORITHM=UNDEFINED/MERGE/TEMPTABLE
    #[serde(skip_serializing_if = "Option::is_none")]
    pub algorithm: Option<String>,
    /// MySQL: DEFINER=user@host
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definer: Option<String>,
    /// MySQL: SQL SECURITY DEFINER/INVOKER; Presto: SECURITY DEFINER/INVOKER
    #[serde(skip_serializing_if = "Option::is_none")]
    pub security: Option<FunctionSecurity>,
    /// True for MySQL-style "SQL SECURITY", false for Presto-style "SECURITY"
    #[serde(default = "default_true")]
    pub security_sql_style: bool,
    /// True when SQL SECURITY appears after the view name (not before VIEW keyword)
    #[serde(default)]
    pub security_after_name: bool,
    /// Whether the query was parenthesized: AS (SELECT ...)
    #[serde(default)]
    pub query_parenthesized: bool,
    /// Teradata: LOCKING mode (ROW, TABLE, DATABASE)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locking_mode: Option<String>,
    /// Teradata: LOCKING access type (ACCESS, READ, WRITE)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locking_access: Option<String>,
    /// Snowflake: COPY GRANTS
    #[serde(default)]
    pub copy_grants: bool,
    /// Snowflake: COMMENT = 'text'
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub comment: Option<String>,
    /// Databricks: the comment as written when it was a raw string or adjacent strings
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment_written: Option<Literal>,
    /// Snowflake: WITH ROW ACCESS POLICY ... clause
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub row_access_policy: Option<String>,
    /// Snowflake: TAG (name='value', ...)
    #[serde(default)]
    pub tags: Vec<(String, String)>,
    /// BigQuery: OPTIONS (key=value, ...)
    #[serde(default)]
    pub options: Vec<Expression>,
    /// Doris: BUILD IMMEDIATE/DEFERRED for materialized views
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub build: Option<String>,
    /// Doris: REFRESH property for materialized views
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub refresh: Option<Box<RefreshTriggerProperty>>,
    /// Doris typed column definitions of a materialized view, used instead of `columns`.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub schema: Option<Box<Schema>>,
    /// Doris: KEY (columns) for materialized views
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub unique_key: Option<Box<UniqueKeyProperty>>,
    /// Redshift: WITH NO SCHEMA BINDING
    #[serde(default)]
    pub no_schema_binding: bool,
    /// Redshift: AUTO REFRESH YES|NO for materialized views
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub auto_refresh: Option<bool>,
    /// ClickHouse: POPULATE / EMPTY before AS in materialized views
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub clickhouse_population: Option<String>,
    /// ClickHouse: ON CLUSTER clause
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_cluster: Option<OnCluster>,
    /// ClickHouse: TO destination_table
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_table: Option<TableRef>,
    /// ClickHouse: Table properties (ENGINE, ORDER BY, SAMPLE, SETTINGS, TTL, etc.) for materialized views
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub table_properties: Vec<Expression>,
    /// Snowflake DCM: written as `DEFINE` instead of `CREATE`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub define: bool,
    /// Snowflake: RECURSIVE VIEW
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recursive: bool,
    /// Snowflake: the words that made the view temporary when they were not TEMPORARY, e.g. `TEMP` or `LOCAL TEMP`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temporary_spelling: Option<String>,
}

impl CreateView {
    pub fn new(name: impl Into<String>, query: Expression) -> Self {
        Self {
            comment_written: None,
            name: TableRef::new(name),
            columns: Vec::new(),
            query,
            or_replace: false,
            or_alter: false,
            if_not_exists: false,
            materialized: false,
            temporary: false,
            secure: false,
            algorithm: None,
            definer: None,
            security: None,
            security_sql_style: true,
            security_after_name: false,
            query_parenthesized: false,
            locking_mode: None,
            locking_access: None,
            copy_grants: false,
            comment: None,
            row_access_policy: None,
            tags: Vec::new(),
            options: Vec::new(),
            build: None,
            refresh: None,
            schema: None,
            unique_key: None,
            no_schema_binding: false,
            auto_refresh: None,
            clickhouse_population: None,
            on_cluster: None,
            to_table: None,
            table_properties: Vec::new(),
            define: false,
            recursive: false,
            temporary_spelling: None,
        }
    }
}

/// DROP VIEW statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DropView {
    pub name: TableRef,
    pub if_exists: bool,
    pub materialized: bool,
}

impl DropView {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: TableRef::new(name),
            if_exists: false,
            materialized: false,
        }
    }
}

/// ALTER VIEW statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlterView {
    pub name: TableRef,
    pub actions: Vec<AlterViewAction>,
    /// MySQL: ALGORITHM = MERGE|TEMPTABLE|UNDEFINED
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub algorithm: Option<String>,
    /// MySQL: DEFINER = 'user'@'host'
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definer: Option<String>,
    /// MySQL: SQL SECURITY = DEFINER|INVOKER
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sql_security: Option<String>,
    /// TSQL: WITH option (SCHEMABINDING, ENCRYPTION, VIEW_METADATA)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with_option: Option<String>,
    /// Hive: Column aliases with optional comments: (c1 COMMENT 'text', c2)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<ViewColumn>,
    /// Databricks: the optional `AS` before a redefining query was not written
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub as_omitted: bool,
}

/// Actions for ALTER VIEW
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AlterViewAction {
    /// Rename the view
    Rename(Box<TableRef>),
    DataMetricFunction(crate::expressions::columns::models::DataMetricFunctionAction),
    /// Change owner
    OwnerTo(Identifier),
    /// Set schema
    SetSchema(Identifier),
    /// Set authorization (Trino/Presto)
    SetAuthorization(String),
    /// Alter column
    AlterColumn {
        name: Identifier,
        action: Box<AlterColumnAction>,
    },
    /// Redefine view as query (SELECT, UNION, etc.)
    AsSelect(Box<Expression>),
    /// Hive: SET TBLPROPERTIES ('key'='value', ...)
    SetTblproperties(Vec<(String, String)>),
    /// Hive: UNSET TBLPROPERTIES ('key1', 'key2', ...)
    UnsetTblproperties(Vec<String>),
    /// Databricks: SET TBLPROPERTIES ( k [ = ] v , ... ), each key and value as written.
    SetTableProperties {
        properties: Vec<(Expression, Expression)>,
        /// The positions in `properties` of values written without the optional `=`
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        without_equals: Vec<usize>,
    },
    /// Databricks: UNSET TBLPROPERTIES [ IF EXISTS ] ( k , ... ), each key as written.
    UnsetTableProperties {
        properties: Vec<Expression>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        if_exists: bool,
    },
}

impl AlterView {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: TableRef::new(name),
            actions: Vec::new(),
            algorithm: None,
            definer: None,
            sql_security: None,
            with_option: None,
            columns: Vec::new(),
            as_omitted: false,
        }
    }
}

/// ALTER INDEX statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlterIndex {
    pub name: Identifier,
    pub table: Option<TableRef>,
    pub actions: Vec<AlterIndexAction>,
}

/// Actions for ALTER INDEX
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AlterIndexAction {
    /// Rename the index
    Rename(Identifier),
    /// Set tablespace
    SetTablespace(Identifier),
    /// Set visibility (MySQL)
    Visible(bool),
}

impl AlterIndex {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: Identifier::new(name),
            table: None,
            actions: Vec::new(),
        }
    }
}

/// CREATE SCHEMA statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateSchema {
    /// Schema name parts, possibly dot-qualified (e.g. [mydb, hr] for "mydb.hr")
    pub name: Vec<Identifier>,
    /// OR REPLACE (Snowflake)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub or_replace: bool,
    pub if_not_exists: bool,
    pub authorization: Option<Identifier>,
    /// CLONE source parts, possibly dot-qualified
    #[serde(default)]
    pub clone_from: Option<Vec<Identifier>>,
    /// AT/BEFORE clause for time travel (Snowflake)
    #[serde(default)]
    pub at_clause: Option<Expression>,
    /// Schema properties like DEFAULT COLLATE
    #[serde(default)]
    pub properties: Vec<Expression>,
    /// Leading comments before the statement
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leading_comments: Vec<String>,
    /// Snowflake `CREATE OR ALTER SCHEMA`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub or_alter: bool,
    /// Snowflake DCM: written as `DEFINE` instead of `CREATE`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub define: bool,
    /// Snowflake: the modifier before SCHEMA as written, e.g. "TRANSIENT"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modifier: Option<String>,
    /// Databricks: the keyword written for the schema when it is a synonym, DATABASE or NAMESPACE
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ast(skip)]
    pub keyword: Option<String>,
    /// Databricks: PROPERTIES when written for the documented WITH DBPROPERTIES
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ast(skip)]
    pub properties_keyword: Option<String>,
}

impl CreateSchema {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: vec![Identifier::new(name)],
            or_replace: false,
            if_not_exists: false,
            authorization: None,
            clone_from: None,
            at_clause: None,
            properties: Vec::new(),
            leading_comments: Vec::new(),
            or_alter: false,
            define: false,
            modifier: None,
            keyword: None,
            properties_keyword: None,
        }
    }
}

/// DROP SCHEMA statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DropSchema {
    pub name: Identifier,
    pub if_exists: bool,
    pub cascade: bool,
    /// RESTRICT, kept apart from the default; left out of the tree when absent
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub restrict: bool,
    /// Databricks: the keyword written for the schema when it is a synonym, DATABASE or NAMESPACE
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ast(skip)]
    pub keyword: Option<String>,
}

impl DropSchema {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: Identifier::new(name),
            if_exists: false,
            cascade: false,
            restrict: false,
            keyword: None,
        }
    }
}

/// DROP NAMESPACE statement (Spark/Databricks - alias for DROP SCHEMA)
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DropNamespace {
    pub name: Identifier,
    pub if_exists: bool,
    pub cascade: bool,
}

impl DropNamespace {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: Identifier::new(name),
            if_exists: false,
            cascade: false,
        }
    }
}

/// CREATE DATABASE statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateDatabase {
    pub name: Identifier,
    /// OR REPLACE (Snowflake)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub or_replace: bool,
    pub if_not_exists: bool,
    pub options: Vec<DatabaseOption>,
    /// Snowflake CLONE source
    #[serde(default)]
    pub clone_from: Option<Identifier>,
    /// AT/BEFORE clause for time travel (Snowflake)
    #[serde(default)]
    pub at_clause: Option<Expression>,
    /// Snowflake clone options, e.g. IGNORE HYBRID TABLES
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub properties: Vec<Expression>,
    /// Snowflake `CREATE OR ALTER DATABASE`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub or_alter: bool,
    /// Snowflake DCM: written as `DEFINE` instead of `CREATE`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub define: bool,
    /// Snowflake: the modifier before DATABASE as written, e.g. "TRANSIENT"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modifier: Option<String>,
    /// Snowflake DCM: the account that qualifies the name in `DEFINE DATABASE <account>.<name>`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<Identifier>,
}

/// Database option
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DatabaseOption {
    CharacterSet(String),
    Collate(String),
    Owner(Identifier),
    Template(Identifier),
    Encoding(String),
    Location(String),
}

impl CreateDatabase {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: Identifier::new(name),
            or_replace: false,
            if_not_exists: false,
            options: Vec::new(),
            clone_from: None,
            at_clause: None,
            properties: Vec::new(),
            or_alter: false,
            define: false,
            modifier: None,
            account: None,
        }
    }
}

/// DROP DATABASE statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DropDatabase {
    pub name: Identifier,
    pub if_exists: bool,
    /// ClickHouse: SYNC modifier
    #[serde(default)]
    pub sync: bool,
    /// Snowflake CASCADE, left out of the tree when absent
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cascade: bool,
    /// Snowflake RESTRICT, left out of the tree when absent
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub restrict: bool,
}

impl DropDatabase {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: Identifier::new(name),
            if_exists: false,
            sync: false,
            cascade: false,
            restrict: false,
        }
    }
}

/// CREATE FUNCTION statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateFunction {
    pub name: TableRef,
    pub parameters: Vec<FunctionParameter>,
    pub return_type: Option<DataType>,
    pub body: Option<FunctionBody>,
    /// Databricks: the string body as written when it was a raw string or adjacent strings
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_written: Option<Literal>,
    pub or_replace: bool,
    /// TSQL: CREATE OR ALTER
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub or_alter: bool,
    pub if_not_exists: bool,
    pub temporary: bool,
    /// Snowflake `CREATE SECURE FUNCTION`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secure: bool,
    /// Snowflake `CREATE EXTERNAL FUNCTION`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub external: bool,
    pub language: Option<String>,
    pub deterministic: Option<bool>,
    pub returns_null_on_null_input: Option<bool>,
    pub security: Option<FunctionSecurity>,
    /// Whether parentheses were present in the original syntax
    #[serde(default = "default_true")]
    pub has_parens: bool,
    /// SQL data access characteristic (CONTAINS SQL, READS SQL DATA, etc.)
    #[serde(default)]
    pub sql_data_access: Option<SqlDataAccess>,
    /// TSQL: RETURNS @var TABLE (col_defs) - stores the variable name and column definitions as raw string
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returns_table_body: Option<String>,
    /// Snowflake `RETURNS TABLE ( ... )` columns with their quoting; a column may have no type
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returns_table_columns: Option<Vec<ColumnDef>>,
    /// Databricks `RETURNS TABLE ( ... )` columns, each read as a parameter is, with its type, NOT NULL, DEFAULT and COMMENT
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub returns_table_parameters: Vec<FunctionParameter>,
    /// True if LANGUAGE clause appears before RETURNS clause
    #[serde(default)]
    pub language_first: bool,
    /// PostgreSQL SET options: SET key = value, SET key FROM CURRENT
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub set_options: Vec<FunctionSetOption>,
    /// True if STRICT was used instead of RETURNS NULL ON NULL INPUT
    #[serde(default)]
    pub strict: bool,
    /// BigQuery: OPTIONS (key=value, ...)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Expression>,
    /// BigQuery: True if this is a TABLE FUNCTION (CREATE TABLE FUNCTION)
    #[serde(default)]
    pub is_table_function: bool,
    /// Original order of function properties (SET, AS, LANGUAGE, etc.)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub property_order: Vec<FunctionPropertyKind>,
    /// Hive: USING JAR|FILE|ARCHIVE '...'
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub using_resources: Vec<FunctionUsingResource>,
    /// Databricks: ENVIRONMENT (dependencies = '...', environment_version = '...')
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub environment: Vec<Expression>,
    /// HANDLER 'handler_function' clause (Databricks)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handler: Option<String>,
    /// Databricks: the handler as written when it was a raw string or adjacent strings
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handler_written: Option<Literal>,
    /// True when the HANDLER clause used Snowflake-style `HANDLER = 'fn'`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub handler_uses_eq: bool,
    /// Snowflake: RUNTIME_VERSION='3.11'
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_version: Option<String>,
    /// Snowflake: PACKAGES=('pkg1', 'pkg2')
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packages: Option<Vec<String>>,
    /// Snowflake: how RUNTIME_VERSION was written when not as a string
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_version_bare: Option<BareValue>,
    /// Snowflake: how each PACKAGES entry not written as a string was written, by its position in `packages`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packages_bare: Vec<(usize, BareValue)>,
    /// PARAMETER STYLE clause (e.g., PANDAS for Databricks)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameter_style: Option<String>,
    /// Snowflake properties such as IMPORTS, SECRETS or SERVICE, and phrases such as COPY GRANTS or NOT NULL, each with its value
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub snowflake_properties: Vec<ObjectProperty>,
    /// DuckDB: a macro's further overloads, each a `CreateFunction` with only its parameters, body and `is_table_function`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overloads: Vec<Expression>,
    /// Snowflake DCM: written as `DEFINE` instead of `CREATE`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub define: bool,
    /// Snowflake: an AGGREGATE function, written `CREATE AGGREGATE FUNCTION`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub aggregate: bool,
    /// Snowflake: the words that made the function temporary when they were not TEMPORARY, e.g. `TEMP`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temporary_spelling: Option<String>,
}

/// A SET option in CREATE FUNCTION (PostgreSQL)
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FunctionSetOption {
    pub name: String,
    pub value: FunctionSetValue,
}

/// The value of a SET option
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FunctionSetValue {
    /// SET key = value (use_to = false) or SET key TO value (use_to = true)
    Value { value: String, use_to: bool },
    /// SET key FROM CURRENT
    FromCurrent,
}

/// SQL data access characteristics for functions
#[derive(sqlbabel_derive::AstNode, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SqlDataAccess {
    /// NO SQL
    NoSql,
    /// CONTAINS SQL
    ContainsSql,
    /// READS SQL DATA
    ReadsSqlData,
    /// MODIFIES SQL DATA
    ModifiesSqlData,
}

/// Types of properties in CREATE FUNCTION for tracking their original order
#[derive(sqlbabel_derive::AstNode, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FunctionPropertyKind {
    /// SET option
    Set,
    /// AS body
    As,
    /// Hive: USING JAR|FILE|ARCHIVE ...
    Using,
    /// LANGUAGE clause
    Language,
    /// IMMUTABLE/VOLATILE/STABLE (determinism)
    Determinism,
    /// CALLED ON NULL INPUT / RETURNS NULL ON NULL INPUT / STRICT
    NullInput,
    /// SECURITY DEFINER/INVOKER
    Security,
    /// SQL data access (CONTAINS SQL, READS SQL DATA, etc.)
    SqlDataAccess,
    /// OPTIONS clause (BigQuery)
    Options,
    /// ENVIRONMENT clause (Databricks)
    Environment,
    /// HANDLER clause (Databricks)
    Handler,
    /// Snowflake: RUNTIME_VERSION='...'
    RuntimeVersion,
    /// Snowflake: PACKAGES=(...)
    Packages,
    /// PARAMETER STYLE clause (Databricks)
    ParameterStyle,
}

/// Hive CREATE FUNCTION resource in a USING clause
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FunctionUsingResource {
    pub kind: String,
    pub uri: String,
    /// Databricks: the resource URI as written when it was a raw string or adjacent strings
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri_written: Option<Literal>,
    /// Databricks: the resource kind was written in backquotes, as in ``USING `JAR` 'uri'``
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kind_quoted: bool,
}

/// Function parameter
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FunctionParameter {
    pub name: Option<Identifier>,
    pub data_type: DataType,
    pub mode: Option<ParameterMode>,
    pub default: Option<Expression>,
    /// Original text of the mode keyword for case-preserving output (e.g., "inout", "VARIADIC")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_text: Option<String>,
    /// Databricks: `NOT NULL` on the parameter
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_null: bool,
    /// Databricks: the NOT of that `NOT NULL` as written, when it is `!`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ast(skip)]
    pub not_written_as: Option<crate::expressions::operators::models::OperatorSpelling>,
    /// Databricks: the parameter's COMMENT
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// Databricks: the comment as written when it was a raw string or adjacent strings
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment_written: Option<Literal>,
    /// SQLBabel: the node's source range, recorded by a parser that sets it.
    #[serde(default, skip_serializing_if = "SourceSpan::is_absent")]
    #[ast(skip)]
    pub span: SourceSpan,
}

/// Parameter mode (IN, OUT, INOUT, VARIADIC)
#[derive(sqlbabel_derive::AstNode, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParameterMode {
    In,
    Out,
    InOut,
    Variadic,
}

/// Function body
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FunctionBody {
    /// AS $$ ... $$ (dollar-quoted)
    Block(String),
    /// AS 'string' (single-quoted string literal body)
    StringLiteral(String),
    /// AS 'expression'
    Expression(Expression),
    /// EXTERNAL NAME 'library'
    External(String),
    /// RETURN expression
    Return(Expression),
    /// BEGIN ... END block with parsed statements
    Statements(Vec<Expression>),
    /// Dollar-quoted body `$$...$$` or `$tag$...$tag$`: content and optional tag.
    DollarQuoted {
        content: String,
        tag: Option<String>,
    },
    /// BEGIN ... END block preserved as raw text (MySQL procedural bodies)
    RawBlock(String),
}

/// Function security (DEFINER, INVOKER, or NONE)
#[derive(sqlbabel_derive::AstNode, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FunctionSecurity {
    Definer,
    Invoker,
    /// StarRocks/MySQL: SECURITY NONE
    None,
}

impl CreateFunction {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            body_written: None,
            handler_written: None,
            name: TableRef::new(name),
            parameters: Vec::new(),
            return_type: None,
            body: None,
            or_replace: false,
            or_alter: false,
            if_not_exists: false,
            temporary: false,
            secure: false,
            external: false,
            language: None,
            deterministic: None,
            returns_null_on_null_input: None,
            security: None,
            has_parens: true,
            sql_data_access: None,
            returns_table_body: None,
            returns_table_columns: None,
            returns_table_parameters: Vec::new(),
            language_first: false,
            set_options: Vec::new(),
            strict: false,
            options: Vec::new(),
            is_table_function: false,
            property_order: Vec::new(),
            using_resources: Vec::new(),
            environment: Vec::new(),
            handler: None,
            handler_uses_eq: false,
            runtime_version: None,
            packages: None,
            runtime_version_bare: None,
            packages_bare: Vec::new(),
            parameter_style: None,
            snowflake_properties: Vec::new(),
            overloads: Vec::new(),
            define: false,
            aggregate: false,
            temporary_spelling: None,
        }
    }
}

/// A value Snowflake usually takes as a string, written instead as a name or a number.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BareValue {
    Name,
    Number,
}

/// DROP FUNCTION statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DropFunction {
    pub name: TableRef,
    pub parameters: Option<Vec<DataType>>,
    pub if_exists: bool,
    pub cascade: bool,
    /// DuckDB: `DROP MACRO TABLE`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub table_macro: bool,
}

impl DropFunction {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: TableRef::new(name),
            parameters: None,
            if_exists: false,
            cascade: false,
            table_macro: false,
        }
    }
}

/// CREATE PROCEDURE statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateProcedure {
    pub name: TableRef,
    pub parameters: Vec<FunctionParameter>,
    pub body: Option<FunctionBody>,
    pub or_replace: bool,
    /// TSQL: CREATE OR ALTER
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub or_alter: bool,
    pub if_not_exists: bool,
    /// Snowflake `CREATE { TEMP | TEMPORARY } PROCEDURE`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub temporary: bool,
    /// Snowflake `CREATE SECURE PROCEDURE`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secure: bool,
    pub language: Option<String>,
    pub security: Option<FunctionSecurity>,
    /// Return type (Snowflake: RETURNS OBJECT, RETURNS VARCHAR, etc.)
    #[serde(default)]
    pub return_type: Option<DataType>,
    /// Execution context (EXECUTE AS CALLER, EXECUTE AS OWNER)
    #[serde(default)]
    pub execute_as: Option<String>,
    /// TSQL WITH options (ENCRYPTION, RECOMPILE, SCHEMABINDING, etc.)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub with_options: Vec<String>,
    /// Snowflake properties such as HANDLER, IMPORTS or COMMENT, and phrases such as COPY GRANTS or NOT NULL, each with its value
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub snowflake_properties: Vec<ObjectProperty>,
    /// Whether the parameter list had parentheses (false for TSQL procedures without parens)
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub has_parens: bool,
    /// Whether the short form PROC was used (instead of PROCEDURE)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub use_proc_keyword: bool,
    /// Snowflake `RETURNS TABLE (...)` columns, possibly none; `return_type` is then absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returns_table: Option<Vec<StructField>>,
    /// Snowflake DCM: written as `DEFINE` instead of `CREATE`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub define: bool,
    /// Snowflake: the words that made the procedure temporary when they were not TEMPORARY, e.g. `TEMP`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temporary_spelling: Option<String>,
}

impl CreateProcedure {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: TableRef::new(name),
            parameters: Vec::new(),
            body: None,
            or_replace: false,
            or_alter: false,
            if_not_exists: false,
            temporary: false,
            secure: false,
            language: None,
            security: None,
            return_type: None,
            execute_as: None,
            with_options: Vec::new(),
            snowflake_properties: Vec::new(),
            has_parens: true,
            use_proc_keyword: false,
            returns_table: None,
            define: false,
            temporary_spelling: None,
        }
    }
}

/// DROP PROCEDURE statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DropProcedure {
    pub name: TableRef,
    pub parameters: Option<Vec<DataType>>,
    pub if_exists: bool,
    pub cascade: bool,
}

impl DropProcedure {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: TableRef::new(name),
            parameters: None,
            if_exists: false,
            cascade: false,
        }
    }
}

/// Sequence property tag for ordering
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SeqPropKind {
    Start,
    Increment,
    Minvalue,
    Maxvalue,
    Cache,
    NoCache,
    Cycle,
    NoCycle,
    OwnedBy,
    Order,
    NoOrder,
    Comment,
    /// SHARING=<value> (Oracle)
    Sharing,
    /// KEEP (Oracle)
    Keep,
    /// NOKEEP (Oracle)
    NoKeep,
    /// SCALE [EXTEND|NOEXTEND] (Oracle)
    Scale,
    /// NOSCALE (Oracle)
    NoScale,
    /// SHARD [EXTEND|NOEXTEND] (Oracle)
    Shard,
    /// NOSHARD (Oracle)
    NoShard,
    /// SESSION (Oracle)
    Session,
    /// GLOBAL (Oracle)
    Global,
    /// NOCACHE (single word, Oracle)
    NoCacheWord,
    /// NOCYCLE (single word, Oracle)
    NoCycleWord,
    /// NOMINVALUE (single word, Oracle)
    NoMinvalueWord,
    /// NOMAXVALUE (single word, Oracle)
    NoMaxvalueWord,
    /// A comma written between two options, which Snowflake reads
    Comma,
}

/// CREATE SYNONYM statement (TSQL)
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateSynonym {
    /// The synonym name (can be qualified: schema.synonym_name)
    pub name: TableRef,
    /// The target object the synonym refers to
    pub target: TableRef,
}

/// CREATE SEQUENCE statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateSequence {
    pub name: TableRef,
    pub if_not_exists: bool,
    pub temporary: bool,
    #[serde(default)]
    pub or_replace: bool,
    /// AS <type> clause (e.g., AS SMALLINT, AS BIGINT)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_type: Option<DataType>,
    pub increment: Option<i64>,
    pub minvalue: Option<SequenceBound>,
    pub maxvalue: Option<SequenceBound>,
    pub start: Option<i64>,
    pub cache: Option<i64>,
    pub cycle: bool,
    pub owned_by: Option<TableRef>,
    /// Whether OWNED BY NONE was specified
    #[serde(default)]
    pub owned_by_none: bool,
    /// Snowflake: ORDER or NOORDER (true = ORDER, false = NOORDER, None = not specified)
    #[serde(default)]
    pub order: Option<bool>,
    /// Snowflake: COMMENT = 'value'
    #[serde(default)]
    pub comment: Option<String>,
    /// SHARING=<value> (Oracle)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sharing: Option<String>,
    /// SCALE modifier: Some("EXTEND"), Some("NOEXTEND"), Some("") for plain SCALE
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_modifier: Option<String>,
    /// SHARD modifier: Some("EXTEND"), Some("NOEXTEND"), Some("") for plain SHARD
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shard_modifier: Option<String>,
    /// Tracks the order in which properties appeared in the source
    #[serde(default)]
    pub property_order: Vec<SeqPropKind>,
    /// Snowflake DCM: written as `DEFINE` instead of `CREATE`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub define: bool,
    /// Snowflake: a COMMENT written as a name instead of a string, with its quoting; `comment` is then None
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment_name: Option<Identifier>,
    /// Snowflake: a START value outside the 64-bit range, as written; `start` is then None
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_text: Option<String>,
    /// Snowflake: written as `CREATE OR ALTER SEQUENCE`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub or_alter: bool,
    /// The optional WITH written before the properties
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub with: bool,
    /// The optional words written in START [ WITH ] [ = ] and INCREMENT [ BY ] [ = ]
    #[serde(default, skip_serializing_if = "SequenceSpelling::is_empty")]
    pub spelling: SequenceSpelling,
}

/// The optional words a sequence's START and INCREMENT were written with.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SequenceSpelling {
    /// `START WITH`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub start_with: bool,
    /// `START [ WITH ] =`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub start_eq: bool,
    /// `INCREMENT BY`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub increment_by: bool,
    /// `INCREMENT [ BY ] =`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub increment_eq: bool,
}

impl SequenceSpelling {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Sequence bound (value or NO MINVALUE/NO MAXVALUE)
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SequenceBound {
    Value(i64),
    None,
}

impl CreateSequence {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: TableRef::new(name),
            if_not_exists: false,
            temporary: false,
            or_replace: false,
            as_type: None,
            increment: None,
            minvalue: None,
            maxvalue: None,
            start: None,
            cache: None,
            cycle: false,
            owned_by: None,
            owned_by_none: false,
            order: None,
            comment: None,
            sharing: None,
            scale_modifier: None,
            shard_modifier: None,
            property_order: Vec::new(),
            define: false,
            comment_name: None,
            start_text: None,
            or_alter: false,
            with: false,
            spelling: SequenceSpelling::default(),
        }
    }
}

/// DROP SEQUENCE statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DropSequence {
    pub name: TableRef,
    pub if_exists: bool,
    pub cascade: bool,
    /// RESTRICT, kept apart from the default; left out of the tree when absent
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub restrict: bool,
}

impl DropSequence {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: TableRef::new(name),
            if_exists: false,
            cascade: false,
            restrict: false,
        }
    }
}

/// ALTER SEQUENCE statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlterSequence {
    pub name: TableRef,
    pub if_exists: bool,
    pub increment: Option<i64>,
    pub minvalue: Option<SequenceBound>,
    pub maxvalue: Option<SequenceBound>,
    pub start: Option<i64>,
    pub restart: Option<Option<i64>>,
    pub cache: Option<i64>,
    pub cycle: Option<bool>,
    pub owned_by: Option<Option<TableRef>>,
    /// The optional words written in START [ WITH ] [ = ] and INCREMENT [ BY ] [ = ]
    #[serde(default, skip_serializing_if = "SequenceSpelling::is_empty")]
    pub spelling: SequenceSpelling,
}

impl AlterSequence {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: TableRef::new(name),
            if_exists: false,
            increment: None,
            minvalue: None,
            maxvalue: None,
            start: None,
            restart: None,
            cache: None,
            cycle: None,
            owned_by: None,
            spelling: SequenceSpelling::default(),
        }
    }
}

/// CREATE TRIGGER statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateTrigger {
    pub name: Identifier,
    pub table: TableRef,
    pub timing: TriggerTiming,
    pub events: Vec<TriggerEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_each: Option<TriggerForEach>,
    pub when: Option<Expression>,
    /// Whether the WHEN clause was parenthesized in the original SQL
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub when_paren: bool,
    pub body: TriggerBody,
    pub or_replace: bool,
    /// TSQL: CREATE OR ALTER
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub or_alter: bool,
    pub constraint: bool,
    pub deferrable: Option<bool>,
    pub initially_deferred: Option<bool>,
    pub referencing: Option<TriggerReferencing>,
    /// SQLite: `TEMP` or `TEMPORARY` was written
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub temporary: bool,
    /// SQLite: how a temporary trigger spells it, when written `TEMP`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temporary_spelling: Option<String>,
    /// SQLite: `IF NOT EXISTS`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub if_not_exists: bool,
    /// SQLite: the schema written before the trigger's name
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<Identifier>,
    /// SQLite: no `BEFORE`, `AFTER` or `INSTEAD OF` was written, so `timing` is SQLite's default
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub timing_omitted: bool,
}

/// Trigger timing (BEFORE, AFTER, INSTEAD OF)
#[derive(sqlbabel_derive::AstNode, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriggerTiming {
    Before,
    After,
    InsteadOf,
}

/// Trigger event (INSERT, UPDATE, DELETE, TRUNCATE)
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TriggerEvent {
    Insert,
    Update(Option<Vec<Identifier>>),
    Delete,
    Truncate,
}

/// Trigger FOR EACH clause
#[derive(sqlbabel_derive::AstNode, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriggerForEach {
    Row,
    Statement,
}

/// Trigger body
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TriggerBody {
    /// EXECUTE FUNCTION/PROCEDURE name(args)
    Execute {
        function: Box<TableRef>,
        args: Vec<Expression>,
    },
    /// BEGIN ... END block
    Block(String),
    /// BEGIN ... END block read as statements, where the dialect's own engine runs them (SQLite)
    Statements(Vec<Expression>),
}

/// Trigger REFERENCING clause
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TriggerReferencing {
    pub old_table: Option<Identifier>,
    pub new_table: Option<Identifier>,
    pub old_row: Option<Identifier>,
    pub new_row: Option<Identifier>,
    /// DuckDB: the OLD TABLE alias was written before the NEW TABLE one
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub old_first: bool,
}

impl CreateTrigger {
    pub fn new(name: impl Into<String>, table: impl Into<String>) -> Self {
        Self {
            name: Identifier::new(name),
            table: TableRef::new(table),
            timing: TriggerTiming::Before,
            events: Vec::new(),
            for_each: Some(TriggerForEach::Row),
            when: None,
            when_paren: false,
            body: TriggerBody::Execute {
                function: Box::new(TableRef::new("")),
                args: Vec::new(),
            },
            or_replace: false,
            or_alter: false,
            constraint: false,
            deferrable: None,
            initially_deferred: None,
            referencing: None,
            temporary: false,
            temporary_spelling: None,
            if_not_exists: false,
            schema: None,
            timing_omitted: false,
        }
    }
}

/// DROP TRIGGER statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DropTrigger {
    pub name: Identifier,
    pub table: Option<TableRef>,
    pub if_exists: bool,
    pub cascade: bool,
    /// SQLite: the schema written before the trigger's name
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<Identifier>,
}

impl DropTrigger {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: Identifier::new(name),
            table: None,
            if_exists: false,
            cascade: false,
            schema: None,
        }
    }
}

/// CREATE TYPE statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateType {
    pub name: TableRef,
    pub definition: TypeDefinition,
    pub if_not_exists: bool,
    /// OR REPLACE clause
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub or_replace: bool,
    /// TEMP or TEMPORARY
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub temporary: bool,
}

/// Type definition
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TypeDefinition {
    /// ENUM type: CREATE TYPE name AS ENUM ('val1', 'val2', ...)
    Enum(Vec<String>),
    /// Composite type: CREATE TYPE name AS (field1 type1, field2 type2, ...)
    Composite(Vec<TypeAttribute>),
    /// Range type: CREATE TYPE name AS RANGE (SUBTYPE = type, ...)
    Range {
        subtype: DataType,
        subtype_diff: Option<String>,
        canonical: Option<String>,
    },
    /// Base type (for advanced usage)
    Base {
        input: String,
        output: String,
        internallength: Option<i32>,
    },
    /// Snowflake user-defined type: CREATE TYPE name AS data_type [COMMENT = 'text']
    Alias {
        data_type: DataType,
        comment: Option<String>,
    },
    /// DuckDB: an ENUM whose values a query gives: CREATE TYPE name AS ENUM ( SELECT ... )
    EnumQuery(Box<Expression>),
    /// Domain type
    Domain {
        base_type: DataType,
        default: Option<Box<Expression>>,
        constraints: Vec<DomainConstraint>,
    },
}

/// Type attribute for composite types
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TypeAttribute {
    pub name: Identifier,
    pub data_type: DataType,
    pub collate: Option<Identifier>,
}

/// Domain constraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DomainConstraint {
    pub name: Option<Identifier>,
    pub check: Expression,
}

impl CreateType {
    pub fn new_enum(name: impl Into<String>, values: Vec<String>) -> Self {
        Self {
            name: TableRef::new(name),
            definition: TypeDefinition::Enum(values),
            if_not_exists: false,
            or_replace: false,
            temporary: false,
        }
    }

    pub fn new_composite(name: impl Into<String>, attributes: Vec<TypeAttribute>) -> Self {
        Self {
            name: TableRef::new(name),
            definition: TypeDefinition::Composite(attributes),
            if_not_exists: false,
            or_replace: false,
            temporary: false,
        }
    }
}

/// DROP TYPE statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DropType {
    pub name: TableRef,
    pub if_exists: bool,
    pub cascade: bool,
}

impl DropType {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: TableRef::new(name),
            if_exists: false,
            cascade: false,
        }
    }
}

/// Snowflake ALTER of an object kind with no statement of its own, e.g. `ALTER TASK t1 RESUME`.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AlterObject {
    /// The object kind, e.g. "TASK", "TASK GRAPH", "SNAPSHOT SET"
    pub kind: String,
    /// The object name; none when the statement leaves it out, as ALTER USER does for the current user
    pub name: Option<TableRef>,
    /// The argument types that identify a function or procedure; a TABLE( ... ) argument is a tuple
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<Expression>,
    /// IF EXISTS clause
    #[serde(default)]
    pub if_exists: bool,
    /// The action's keywords, e.g. "RESUME", "MODIFY RUN", "UNSET TAG"; left out of a serialized tree when none was written
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub action: String,
    /// IF EXISTS on the action's own object, as in Snowflake's `MODIFY PAT IF EXISTS t1 SET ...`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub operand_if_exists: bool,
    /// IF NOT EXISTS on the action's own object, as in Snowflake's `ADD PAT IF NOT EXISTS t1`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub operand_if_not_exists: bool,
    /// The action's operands in order: names, values, a condition or a statement
    #[serde(default)]
    pub operands: Vec<Expression>,
    /// The properties the action sets or unsets; an unset property has no value
    #[serde(default)]
    pub properties: Vec<ObjectProperty>,
    /// The class of a Snowflake class instance, e.g. `SNOWFLAKE.CORE.BUDGET`; `kind` is then "INSTANCE"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<TableRef>,
}

/// Snowflake CREATE of an object from another source, e.g. `CREATE DATABASE d1 FROM SHARE a1.s1`.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateObject {
    /// The object kind, e.g. "DATABASE", "SCHEMA", "TABLE", "DYNAMIC TABLE"
    pub kind: String,
    /// A modifier before the kind, e.g. "TRANSIENT"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modifier: Option<String>,
    /// OR REPLACE clause
    #[serde(default)]
    pub or_replace: bool,
    /// OR ALTER clause
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub or_alter: bool,
    /// IF NOT EXISTS clause
    #[serde(default)]
    pub if_not_exists: bool,
    /// The object name
    pub name: TableRef,
    /// The source's keywords: "BACKUP SET", "SHARE", "REPLICA" or "ARCHIVE"; empty without one, and then left out of the tree
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// The words written before the source's object type, in order, e.g. `DYNAMIC` and `ICEBERG` in a backup set's `FOR DYNAMIC ICEBERG TABLE`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_modifiers: Vec<String>,
    /// The source's operands in order: names, an identifier string or a condition
    #[serde(default)]
    pub operands: Vec<Expression>,
    /// The properties set after the source
    #[serde(default)]
    pub properties: Vec<ObjectProperty>,
    /// The out-of-line constraints of a Snowflake DEFINE, ICEBERG or DYNAMIC table
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<TableConstraint>,
    /// Snowflake DCM: written as `DEFINE` instead of `CREATE`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub define: bool,
    /// The class of a Snowflake class instance, e.g. `SNOWFLAKE.CORE.BUDGET`; `kind` is then "INSTANCE"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<TableRef>,
    /// The parenthesised signature of a policy or function-like object, possibly empty
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<Vec<FunctionParameter>>,
    /// The type after RETURNS
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returns: Option<DataType>,
    /// The body after AS or `->`: an expression, a string or a statement
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Box<Expression>>,
}

impl Default for CreateObject {
    fn default() -> Self {
        Self {
            kind: String::new(),
            modifier: None,
            or_replace: false,
            or_alter: false,
            if_not_exists: false,
            name: TableRef::new(String::new()),
            source: String::new(),
            source_modifiers: Vec::new(),
            operands: Vec::new(),
            properties: Vec::new(),
            constraints: Vec::new(),
            define: false,
            class: None,
            signature: None,
            returns: None,
            body: None,
        }
    }
}

/// One property of a Snowflake ALTER action, e.g. `SCHEDULE = '1 MINUTE'` or `TAG t1 = 'v'`.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ObjectProperty {
    /// The property's keywords, e.g. "SCHEDULE", "CONTACT", "TAG", "EXECUTE AS USER"
    pub kind: String,
    /// The name it qualifies: the tag name, the contact purpose or a TASK_DEFAULTS property
    #[serde(default)]
    pub name: Option<Identifier>,
    /// The value, absent for an unset property
    #[serde(default)]
    pub value: Option<Expression>,
    /// Whether the name was written as a string literal, as Snowflake admits for a contact purpose
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub string_name: bool,
    /// Whether the kind is a parameter name written as a quoted identifier, kept as written
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quoted: bool,
    /// Whether the optional WITH was written before it, as in Snowflake's `WITH TAG ( ... )`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub with: bool,
    /// The type after RETURNS when the value is a body, as in `MAX_ROWS AS ( ) RETURNS <type> -> <expression>`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returns: Option<DataType>,
    /// Whether the optional COLUMN was written before the column the property names, as in Snowflake's `MODIFY COLUMN <column> SET MASKING POLICY`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub column_keyword: bool,
    /// Whether an optional `=` was written before the value, as in Snowflake's ALTER SEQUENCE SET INCREMENT [ BY ] [ = ]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub eq: bool,
    /// Whether a comma was written after it, before the next property, which Snowflake reads where a page shows none
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub comma: bool,
}

/// Snowflake `EXECUTE ALERT | TASK [ GRAPH ] | DCM PROJECT <name>` with its action.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecuteObject {
    /// The object kind as written in upper case, such as `TASK GRAPH`.
    pub kind: String,
    /// The object name; none for a job service or inference job, which names no object
    pub name: Option<TableRef>,
    /// The action words in upper case, such as `RETRY LAST` or `PURGE`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// `RETRY GRAPH RUN GROUP '<id>'`: the graph run group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Expression>,
    /// `PURGE AS "<alias>"`: the deployment alias.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<Identifier>,
    /// `USING CONFIG = <configuration>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<Expression>,
    /// The clauses and options of a job, notebook, dbt or code bundle, such as `IN COMPUTE POOL` or `ARGS`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub properties: Vec<ObjectProperty>,
}

/// A GRANT/REVOKE privilege with optional columns, such as `UPDATE(c1, c2)`.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Privilege {
    /// The privilege name (e.g., SELECT, INSERT, UPDATE, ALL)
    pub name: String,
    /// Optional column list for column-level privileges (e.g., UPDATE(col1, col2))
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
    /// The class a Snowflake `CREATE SNOWFLAKE.<schema>.<class>` privilege creates, where a schema left out of `SNOWFLAKE..<class>` stays a null part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<TableRef>,
}

/// Principal in GRANT/REVOKE (user, role, etc.)
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GrantPrincipal {
    /// The name of the principal
    pub name: Identifier,
    /// Whether prefixed with ROLE keyword
    pub is_role: bool,
    /// Whether prefixed with GROUP keyword (Redshift)
    #[serde(default)]
    pub is_group: bool,
    /// Whether prefixed with SHARE keyword (Snowflake)
    #[serde(default)]
    pub is_share: bool,
    /// Snowflake: the grantee kind, such as ROLE, DATABASE ROLE, APPLICATION or USER
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// BigQuery: a grantee string written raw or as adjacent pieces, as written; absent for one plain string
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written: Option<Literal>,
}

/// GRANT statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Grant {
    /// Privileges to grant (e.g., SELECT, INSERT, UPDATE(col1, col2))
    pub privileges: Vec<Privilege>,
    /// Object kind (TABLE, SCHEMA, FUNCTION, etc.)
    pub kind: Option<String>,
    /// Snowflake: CALLER or INHERITED CALLER, written once before the whole privilege list
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caller: Option<String>,
    /// Snowflake: ALL or FUTURE before a plural object kind, as in ON ALL TABLES IN SCHEMA s1
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bulk: Option<String>,
    /// Snowflake: the container kind after IN, such as DATABASE, SCHEMA or ACCOUNT, that `securable` names
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    /// The object to grant on; None when the kind names it alone, as Snowflake's ON ACCOUNT
    pub securable: Option<Identifier>,
    /// Function parameter types (for FUNCTION kind)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub function_params: Vec<String>,
    /// The grantees
    pub principals: Vec<GrantPrincipal>,
    /// WITH GRANT OPTION
    pub grant_option: bool,
    /// TSQL: AS principal (the grantor role)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_principal: Option<Identifier>,
    /// Snowflake GRANT OWNERSHIP: COPY or REVOKE CURRENT GRANTS
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_grants: Option<String>,
    /// PostgreSQL: the objects in order, e.g. names, signatures or large object numbers; empty when `securable` is the one object
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<Expression>,
    /// PostgreSQL: GRANTED BY role
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_by: Option<Expression>,
    /// PostgreSQL role membership options in order, e.g. `(ADMIN, true)` or `(INHERIT, false)`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Expression>,
    /// Snowflake: the class written before the instance in `ON <class_name> <instance_name>`; `kind` is then none
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<TableRef>,
    /// Snowflake: the service of a SERVICE ROLE written `<service>!<role>`; `securable` is then the role
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<TableRef>,
}

/// REVOKE statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Revoke {
    /// Privileges to revoke (e.g., SELECT, INSERT, UPDATE(col1, col2))
    pub privileges: Vec<Privilege>,
    /// Object kind (TABLE, SCHEMA, FUNCTION, etc.)
    pub kind: Option<String>,
    /// Snowflake: CALLER or INHERITED CALLER, written once before the whole privilege list
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caller: Option<String>,
    /// Snowflake: ALL or FUTURE before a plural object kind, as in ON ALL TABLES IN SCHEMA s1
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bulk: Option<String>,
    /// Snowflake: the container kind after IN, such as DATABASE, SCHEMA or ACCOUNT, that `securable` names
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    /// The object to revoke from; None when the kind names it alone, as Snowflake's ON ACCOUNT
    pub securable: Option<Identifier>,
    /// Function parameter types (for FUNCTION kind)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub function_params: Vec<String>,
    /// The grantees
    pub principals: Vec<GrantPrincipal>,
    /// GRANT OPTION FOR
    pub grant_option: bool,
    /// CASCADE
    pub cascade: bool,
    /// RESTRICT
    #[serde(default)]
    pub restrict: bool,
    /// PostgreSQL: the objects in order, e.g. names, signatures or large object numbers; empty when `securable` is the one object
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<Expression>,
    /// PostgreSQL: GRANTED BY role
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_by: Option<Expression>,
    /// PostgreSQL role membership options revoked, e.g. `ADMIN` in `REVOKE ADMIN OPTION FOR`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Expression>,
    /// Snowflake: the class written before the instance in `ON <class_name> <instance_name>`; `kind` is then none
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<TableRef>,
    /// Snowflake: the service of a SERVICE ROLE written `<service>!<role>`; `securable` is then the role
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<TableRef>,
}

/// PostgreSQL ALTER DEFAULT PRIVILEGES: a GRANT or REVOKE on objects created later.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlterDefaultPrivileges {
    /// The FOR ROLE and IN SCHEMA options in order, e.g. `(FOR ROLE, (r1, r2))`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Expression>,
    /// The GRANT or REVOKE, whose kind names the objects, e.g. TABLES
    pub action: Expression,
}

/// SQLite: `RAISE ( IGNORE )` or `RAISE ( ROLLBACK | ABORT | FAIL , message )` in a trigger program.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Raise {
    /// The action as written: `IGNORE`, `ROLLBACK`, `ABORT` or `FAIL`
    pub action: String,
    /// The error message; absent after `IGNORE`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<Box<Expression>>,
}

/// SQLite: `CREATE VIRTUAL TABLE [IF NOT EXISTS] name USING module [( arguments )]`.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateVirtualTable {
    pub name: TableRef,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub if_not_exists: bool,
    pub module: Identifier,
    /// Each module argument's text as written, which SQLite passes to the module unparsed; absent without parentheses
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Vec<String>>,
}
