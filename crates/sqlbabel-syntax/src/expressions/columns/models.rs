//! Data models of expressions columns.

use serde::Deserialize;
use serde::Serialize;

use crate::expressions::names::models::Identifier;
use crate::expressions::names::models::Literal;
use crate::expressions::names::models::TableRef;
use crate::expressions::tables::models::ConstraintType;
use crate::expressions::tables::models::IndexKeyPart;
use crate::expressions::tables::models::OnCluster;
use crate::expressions::tables::models::SortOrder;
use crate::expressions::tables::models::Tags;
use crate::expressions::tables::models::TiDBAutoRandom;
use crate::expressions::tables::models::TiDBTableOption;
use crate::expressions::tree::models::Expression;
use crate::expressions::types::models::DataType;

/// Column definition in CREATE TABLE
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnDef {
    pub name: Identifier,
    /// The column's type; a column written without one, as in a CTAS column list, has none
    #[serde(
        default = "DataType::unknown",
        skip_serializing_if = "DataType::is_unknown"
    )]
    pub data_type: DataType,
    pub nullable: Option<bool>,
    pub default: Option<Expression>,
    pub primary_key: bool,
    /// Sort order for PRIMARY KEY (ASC/DESC)
    #[serde(default)]
    pub primary_key_order: Option<SortOrder>,
    pub unique: bool,
    /// PostgreSQL 15+: UNIQUE NULLS NOT DISTINCT
    #[serde(default)]
    pub unique_nulls_not_distinct: bool,
    pub auto_increment: bool,
    /// Snowflake: the identity was written IDENTITY rather than AUTOINCREMENT
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub identity_spelling: bool,
    /// Snowflake: the identity's start and step were written START and INCREMENT rather than in parentheses
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub identity_start_keyword: bool,
    /// TiDB distributed primary-key allocation attribute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_random: Option<TiDBAutoRandom>,
    pub comment: Option<String>,
    /// Databricks: the comment as written when it was a raw string or adjacent strings
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment_written: Option<Literal>,
    pub constraints: Vec<ColumnConstraint>,
    /// Track original order of constraints for accurate regeneration
    #[serde(default)]
    pub constraint_order: Vec<ConstraintType>,
    /// Snowflake modifiers written after an inline constraint, such as RELY or NOT ENFORCED, each with the `constraint_order` index of the constraint they follow.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constraint_modifiers: Vec<(usize, ConstraintModifiers)>,
    /// Snowflake CONSTRAINT names with their quoting, each with the `constraint_order` index of the constraint it names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constraint_names: Vec<(usize, Identifier)>,
    /// Teradata: FORMAT 'pattern'
    #[serde(default)]
    pub format: Option<String>,
    /// Teradata: TITLE 'title'
    #[serde(default)]
    pub title: Option<String>,
    /// Teradata: INLINE LENGTH n
    #[serde(default)]
    pub inline_length: Option<u64>,
    /// Teradata: COMPRESS or COMPRESS (values) or COMPRESS 'value'
    #[serde(default)]
    pub compress: Option<Vec<Expression>>,
    /// Teradata: CHARACTER SET name
    #[serde(default)]
    pub character_set: Option<String>,
    /// Teradata: UPPERCASE
    #[serde(default)]
    pub uppercase: bool,
    /// Teradata: CASESPECIFIC / NOT CASESPECIFIC (None = not specified, Some(true) = CASESPECIFIC, Some(false) = NOT CASESPECIFIC)
    #[serde(default)]
    pub casespecific: Option<bool>,
    /// Snowflake: AUTOINCREMENT START value
    #[serde(default)]
    pub auto_increment_start: Option<Box<Expression>>,
    /// Snowflake: AUTOINCREMENT INCREMENT value
    #[serde(default)]
    pub auto_increment_increment: Option<Box<Expression>>,
    /// Snowflake: AUTOINCREMENT ORDER/NOORDER (true = ORDER, false = NOORDER, None = not specified)
    #[serde(default)]
    pub auto_increment_order: Option<bool>,
    /// MySQL: UNSIGNED modifier
    #[serde(default)]
    pub unsigned: bool,
    /// MySQL: ZEROFILL modifier
    #[serde(default)]
    pub zerofill: bool,
    /// MySQL: ON UPDATE expression (e.g., ON UPDATE CURRENT_TIMESTAMP)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_update: Option<Expression>,
    /// MySQL: column VISIBLE/INVISIBLE modifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    /// Named constraint for UNIQUE (e.g., CONSTRAINT must_be_different UNIQUE)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unique_constraint_name: Option<String>,
    /// Named constraint for NOT NULL (e.g., CONSTRAINT present NOT NULL)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_null_constraint_name: Option<String>,
    /// Named constraint for PRIMARY KEY (e.g., CONSTRAINT pk_name PRIMARY KEY)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_key_constraint_name: Option<String>,
    /// Named constraint for CHECK (e.g., CONSTRAINT chk_name CHECK(...))
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_constraint_name: Option<String>,
    /// BigQuery: OPTIONS (key=value, ...) on column
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Expression>,
    /// SQLite: Column definition without explicit type
    #[serde(default)]
    pub no_type: bool,
    /// Redshift: ENCODE encoding_type (e.g., ZSTD, DELTA, LZO, etc.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    /// ClickHouse: CODEC(LZ4HC(9), ZSTD, DELTA)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codec: Option<String>,
    /// Ordered codec names and calls, including their arguments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub codecs: Vec<Expression>,
    /// ClickHouse: EPHEMERAL [expr] modifier
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ephemeral: Option<Option<Box<Expression>>>,
    /// ClickHouse: MATERIALIZED expr modifier
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub materialized_expr: Option<Box<Expression>>,
    /// ClickHouse: ALIAS expr modifier
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias_expr: Option<Box<Expression>>,
    /// ClickHouse: TTL expr modifier on columns
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl_expr: Option<Box<Expression>>,
    /// TSQL: NOT FOR REPLICATION
    #[serde(default)]
    pub not_for_replication: bool,
}

impl ColumnDef {
    pub fn new(name: impl Into<String>, data_type: DataType) -> Self {
        Self {
            comment_written: None,
            name: Identifier::new(name),
            data_type,
            nullable: None,
            default: None,
            primary_key: false,
            primary_key_order: None,
            unique: false,
            unique_nulls_not_distinct: false,
            auto_increment: false,
            identity_spelling: false,
            identity_start_keyword: false,
            auto_random: None,
            comment: None,
            constraints: Vec::new(),
            constraint_order: Vec::new(),
            constraint_modifiers: Vec::new(),
            constraint_names: Vec::new(),
            format: None,
            title: None,
            inline_length: None,
            compress: None,
            character_set: None,
            uppercase: false,
            casespecific: None,
            auto_increment_start: None,
            auto_increment_increment: None,
            auto_increment_order: None,
            unsigned: false,
            zerofill: false,
            on_update: None,
            visible: None,
            unique_constraint_name: None,
            not_null_constraint_name: None,
            primary_key_constraint_name: None,
            check_constraint_name: None,
            options: Vec::new(),
            no_type: false,
            encoding: None,
            codec: None,
            codecs: Vec::new(),
            ephemeral: None,
            materialized_expr: None,
            alias_expr: None,
            ttl_expr: None,
            not_for_replication: false,
        }
    }
}

/// Column-level constraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ColumnConstraint {
    NotNull,
    Null,
    Unique,
    PrimaryKey,
    Default(Expression),
    Check(Expression),
    References(Box<ForeignKeyRef>),
    GeneratedAsIdentity(GeneratedAsIdentity),
    Collate(Identifier),
    /// Snowflake: COLLATE '<collation_specification>', a string literal
    CollateString(String),
    Comment(String),
    /// Snowflake: TAG (key='value', ...)
    Tags(Tags),
    /// Generated column: GENERATED ALWAYS AS (expr) STORED|VIRTUAL, or TSQL AS (expr) PERSISTED.
    ComputedColumn(ComputedColumn),
    /// TSQL temporal: GENERATED ALWAYS AS ROW START|END [HIDDEN]
    GeneratedAsRow(GeneratedAsRow),
    /// PATH constraint for XMLTABLE/JSON_TABLE columns: PATH 'xpath'
    Path(Expression),
}

/// Computed/generated column constraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputedColumn {
    /// The expression that computes the column value
    pub expression: Box<Expression>,
    /// PERSISTED (TSQL) or STORED (MySQL/PostgreSQL) = true; VIRTUAL = false; None = not specified
    #[serde(default)]
    pub persisted: bool,
    /// NOT NULL (TSQL computed columns)
    #[serde(default)]
    pub not_null: bool,
    /// Persistence keyword (STORED, VIRTUAL or PERSISTED); `None` uses the dialect's default.
    #[serde(default)]
    pub persistence_kind: Option<String>,
    /// Optional data type for SingleStore: AS (expr) PERSISTED TYPE NOT NULL
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_type: Option<DataType>,
    /// Snowflake: written GENERATED ALWAYS AS rather than a bare AS
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub generated_always: bool,
}

/// TSQL temporal column constraint: GENERATED ALWAYS AS ROW START|END [HIDDEN]
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneratedAsRow {
    /// true = ROW START, false = ROW END
    pub start: bool,
    /// HIDDEN modifier
    #[serde(default)]
    pub hidden: bool,
}

/// Generated identity column constraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneratedAsIdentity {
    /// True for ALWAYS, False for BY DEFAULT
    pub always: bool,
    /// ON NULL (only valid with BY DEFAULT)
    pub on_null: bool,
    /// START WITH value
    pub start: Option<Box<Expression>>,
    /// INCREMENT BY value
    pub increment: Option<Box<Expression>>,
    /// MINVALUE
    pub minvalue: Option<Box<Expression>>,
    /// MAXVALUE
    pub maxvalue: Option<Box<Expression>>,
    /// CYCLE option - Some(true) = CYCLE, Some(false) = NO CYCLE, None = not specified
    pub cycle: Option<bool>,
}

/// Constraint modifiers (shared between table-level constraints)
#[derive(sqlbabel_derive::AstNode, Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ConstraintModifiers {
    /// ENFORCED / NOT ENFORCED
    pub enforced: Option<bool>,
    /// DEFERRABLE / NOT DEFERRABLE
    pub deferrable: Option<bool>,
    /// INITIALLY DEFERRED / INITIALLY IMMEDIATE
    pub initially_deferred: Option<bool>,
    /// NORELY (Oracle)
    pub norely: bool,
    /// RELY (Oracle)
    pub rely: bool,
    /// ENABLE / DISABLE (Snowflake)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// VALIDATE / NOVALIDATE after ENABLE or DISABLE (Snowflake)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validated: Option<bool>,
    /// USING index type (MySQL): BTREE or HASH
    #[serde(default)]
    pub using: Option<String>,
    /// True if USING appeared before columns (MySQL: INDEX USING BTREE (col) vs INDEX (col) USING BTREE)
    #[serde(default)]
    pub using_before_columns: bool,
    /// MySQL index COMMENT 'text'
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// MySQL index VISIBLE/INVISIBLE
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    /// MySQL ENGINE_ATTRIBUTE = 'value'
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine_attribute: Option<String>,
    /// MySQL WITH PARSER name
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with_parser: Option<String>,
    /// PostgreSQL NOT VALID (constraint is not validated against existing data)
    #[serde(default)]
    pub not_valid: bool,
    /// TSQL CLUSTERED/NONCLUSTERED modifier
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clustered: Option<String>,
    /// SQLite ON CONFLICT clause: ROLLBACK, ABORT, FAIL, IGNORE, or REPLACE
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_conflict: Option<String>,
    /// TSQL WITH options (e.g., PAD_INDEX=ON, STATISTICS_NORECOMPUTE=OFF)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub with_options: Vec<(String, String)>,
    /// TSQL ON filegroup (e.g., ON [INDEX], ON [PRIMARY])
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_filegroup: Option<Identifier>,
    /// Snowflake's constraint property words in order, such as `NOT ENFORCED` or `ENABLE VALIDATE`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub properties: Vec<String>,
}

/// Table-level constraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TableConstraint {
    PrimaryKey {
        name: Option<Identifier>,
        columns: Vec<Identifier>,
        /// Structured quoted, prefixed or ordered keys; authoritative over `columns` when set.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        key_parts: Vec<IndexKeyPart>,
        /// Databricks primary-key columns marked with the TIMESERIES attribute.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        timeseries_columns: Vec<Identifier>,
        /// INCLUDE (columns) - non-key columns included in the index (PostgreSQL)
        #[serde(default)]
        include_columns: Vec<Identifier>,
        #[serde(default)]
        modifiers: ConstraintModifiers,
        /// Whether the CONSTRAINT keyword was used (vs MySQL's `PRIMARY KEY name (cols)` syntax)
        #[serde(default)]
        has_constraint_keyword: bool,
        /// SQLite: `AUTOINCREMENT` after the key's column
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        autoincrement: bool,
    },
    Unique {
        name: Option<Identifier>,
        columns: Vec<Identifier>,
        /// Structured quoted, prefixed or ordered keys, as for `PrimaryKey`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        key_parts: Vec<IndexKeyPart>,
        /// Whether columns are parenthesized (false for UNIQUE idx_name without parens)
        #[serde(default)]
        columns_parenthesized: bool,
        #[serde(default)]
        modifiers: ConstraintModifiers,
        /// Whether the CONSTRAINT keyword was used (vs MySQL's `UNIQUE name (cols)` syntax)
        #[serde(default)]
        has_constraint_keyword: bool,
        /// PostgreSQL 15+: NULLS NOT DISTINCT
        #[serde(default)]
        nulls_not_distinct: bool,
    },
    ForeignKey {
        name: Option<Identifier>,
        columns: Vec<Identifier>,
        #[serde(default)]
        references: Option<Box<ForeignKeyRef>>,
        /// ON DELETE action when REFERENCES is absent
        #[serde(default)]
        on_delete: Option<ReferentialAction>,
        /// ON UPDATE action when REFERENCES is absent
        #[serde(default)]
        on_update: Option<ReferentialAction>,
        #[serde(default)]
        modifiers: ConstraintModifiers,
    },
    Check {
        name: Option<Identifier>,
        expression: Expression,
        #[serde(default)]
        modifiers: ConstraintModifiers,
    },
    /// ClickHouse ASSUME constraint (query optimization assumption)
    Assume {
        name: Option<Identifier>,
        expression: Expression,
    },
    /// TSQL named DEFAULT constraint: CONSTRAINT name DEFAULT value FOR column
    Default {
        name: Option<Identifier>,
        expression: Expression,
        column: Identifier,
    },
    /// INDEX / KEY constraint (MySQL)
    Index {
        name: Option<Identifier>,
        columns: Vec<Identifier>,
        /// Expression key parts, for functional index keys `columns` cannot hold.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        key_parts: Vec<IndexKeyPart>,
        /// Index kind: UNIQUE, FULLTEXT, SPATIAL, etc.
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        modifiers: ConstraintModifiers,
        /// True if KEY keyword was used instead of INDEX
        #[serde(default)]
        use_key_keyword: bool,
        /// ClickHouse: indexed expression (instead of columns)
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expression: Option<Box<Expression>>,
        /// ClickHouse: TYPE type_func(args)
        #[serde(default, skip_serializing_if = "Option::is_none")]
        index_type: Option<Box<Expression>>,
        /// ClickHouse: GRANULARITY n
        #[serde(default, skip_serializing_if = "Option::is_none")]
        granularity: Option<Box<Expression>>,
        /// Snowflake hybrid table: INCLUDE (columns) stored with the index
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        include_columns: Vec<Identifier>,
    },
    /// ClickHouse PROJECTION definition
    Projection {
        name: Identifier,
        expression: Expression,
    },
    /// PostgreSQL LIKE clause: LIKE source_table [INCLUDING|EXCLUDING options]
    Like {
        source: TableRef,
        /// Options as (INCLUDING|EXCLUDING, property) pairs
        options: Vec<(LikeOptionAction, String)>,
    },
    /// TSQL PERIOD FOR SYSTEM_TIME (start_col, end_col)
    PeriodForSystemTime {
        start_col: Identifier,
        end_col: Identifier,
    },
    /// PostgreSQL EXCLUDE [USING method] (element WITH operator, ...) constraint.
    Exclude {
        name: Option<Identifier>,
        /// Index access method (gist, btree, etc.)
        #[serde(default)]
        using: Option<String>,
        /// Elements: (expression, operator) pairs
        elements: Vec<ExcludeElement>,
        /// INCLUDE columns
        #[serde(default)]
        include_columns: Vec<Identifier>,
        /// WHERE predicate
        #[serde(default)]
        where_clause: Option<Box<Expression>>,
        /// WITH (storage_parameters)
        #[serde(default)]
        with_params: Vec<(String, String)>,
        /// USING INDEX TABLESPACE tablespace_name
        #[serde(default)]
        using_index_tablespace: Option<String>,
        #[serde(default)]
        modifiers: ConstraintModifiers,
    },
    /// Snowflake TAG clause: TAG (key='value', key2='value2')
    Tags(Tags),
    /// PostgreSQL table-level INITIALLY DEFERRED/IMMEDIATE default for deferrable constraints.
    InitiallyDeferred {
        /// true = INITIALLY DEFERRED, false = INITIALLY IMMEDIATE
        deferred: bool,
    },
}

/// Element in an EXCLUDE constraint: expression WITH operator
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExcludeElement {
    /// The column expression (may include operator class, ordering, nulls)
    pub expression: String,
    /// The operator (e.g., &&, =)
    pub operator: String,
}

/// Action for LIKE clause options
#[derive(sqlbabel_derive::AstNode, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LikeOptionAction {
    Including,
    Excluding,
}

/// MATCH type for foreign keys
#[derive(sqlbabel_derive::AstNode, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchType {
    Full,
    Partial,
    Simple,
}

/// Foreign key reference
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForeignKeyRef {
    pub table: TableRef,
    pub columns: Vec<Identifier>,
    pub on_delete: Option<ReferentialAction>,
    pub on_update: Option<ReferentialAction>,
    /// True if ON UPDATE appears before ON DELETE in the original SQL
    #[serde(default)]
    pub on_update_first: bool,
    /// MATCH clause (FULL, PARTIAL, SIMPLE)
    #[serde(default)]
    pub match_type: Option<MatchType>,
    /// True if MATCH appears after ON DELETE/ON UPDATE clauses
    #[serde(default)]
    pub match_after_actions: bool,
    /// CONSTRAINT name (e.g., CONSTRAINT fk_name REFERENCES ...)
    #[serde(default)]
    pub constraint_name: Option<String>,
    /// DEFERRABLE / NOT DEFERRABLE
    #[serde(default)]
    pub deferrable: Option<bool>,
    /// Snowflake: FOREIGN KEY REFERENCES (includes FOREIGN KEY keywords before REFERENCES)
    #[serde(default)]
    pub has_foreign_key_keywords: bool,
    /// Databricks: the options in written order, when one repeats or MATCH sits between the actions
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub written_order: Vec<String>,
}

/// Referential action for foreign keys
#[derive(sqlbabel_derive::AstNode, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReferentialAction {
    Cascade,
    SetNull,
    SetDefault,
    Restrict,
    NoAction,
}

/// ALTER TABLE statement
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlterTable {
    pub name: TableRef,
    pub actions: Vec<AlterTableAction>,
    /// IF EXISTS clause
    #[serde(default)]
    pub if_exists: bool,
    /// MySQL: ALGORITHM=INPLACE|COPY|DEFAULT|INSTANT
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub algorithm: Option<String>,
    /// MySQL: LOCK=NONE|SHARED|DEFAULT|EXCLUSIVE
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock: Option<String>,
    /// TSQL: WITH CHECK / WITH NOCHECK modifier before ADD CONSTRAINT
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with_check: Option<String>,
    /// Hive: PARTITION clause before actions (e.g., ALTER TABLE x PARTITION(y=z) ADD COLUMN ...)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partition: Option<Vec<(Identifier, Expression)>>,
    /// ClickHouse: ON CLUSTER clause for distributed DDL
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_cluster: Option<OnCluster>,
    /// Snowflake: ALTER ICEBERG TABLE
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_modifier: Option<String>,
    /// Databricks: the ADD or DROP COLUMN list was written in parentheses
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub columns_parenthesized: bool,
}

impl AlterTable {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: TableRef::new(name),
            actions: Vec::new(),
            if_exists: false,
            algorithm: None,
            lock: None,
            with_check: None,
            partition: None,
            on_cluster: None,
            table_modifier: None,
            columns_parenthesized: false,
        }
    }
}

/// Column position for ADD COLUMN (MySQL/MariaDB)
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ColumnPosition {
    First,
    After(Identifier),
}

/// Snowflake `{ ADD | DROP | MODIFY } DATA METRIC FUNCTION <name> ON ( ... ) [ <clause> ], ...`.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataMetricFunctionAction {
    /// `ADD`, `DROP` or `MODIFY`.
    pub kind: String,
    pub items: Vec<DataMetricFunctionItem>,
}

/// Snowflake `{ CREATE | DEFINE } [ SECURE ] DATA METRIC FUNCTION`.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateDataMetricFunction {
    /// The leading keyword: "CREATE" or "DEFINE".
    pub verb: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub or_replace: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub or_alter: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secure: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub if_not_exists: bool,
    pub name: TableRef,
    pub arguments: Vec<DataMetricTableArgument>,
    pub return_type: DataType,
    /// `NULL` as true or `NOT NULL` as false after the return type, absent without either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nullable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<Identifier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<Expression>,
    /// The `AS` body, a string literal.
    pub body: Expression,
}

/// One `<name> TABLE ( <column> <type>, ... )` argument of a data metric function.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataMetricTableArgument {
    pub name: Identifier,
    pub columns: Vec<DataMetricColumn>,
}

/// One `<column> <type>` of a data metric function's table argument.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataMetricColumn {
    pub name: Identifier,
    pub data_type: DataType,
}

/// One `<name> ON ( <argument>, ... )` of a data metric function action, with its clauses.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataMetricFunctionItem {
    pub name: TableRef,
    pub arguments: Vec<Expression>,
    /// `ON ( , <argument> )`: the column before the first comma was left out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub column_omitted: bool,
    /// The `TABLE ( <table> ( <column> , ... ) )` argument after the columns, when given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referenced_table: Option<DataMetricReference>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clauses: Vec<DataMetricFunctionClause>,
}

/// A table a data metric function compares with, and the columns it reads there.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataMetricReference {
    pub table: TableRef,
    pub columns: Vec<Identifier>,
}

/// A clause after a data metric function's arguments.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DataMetricFunctionClause {
    /// `SENSITIVITY = <value>` or `ANOMALY_DETECTION = <value>`.
    Property {
        name: String,
        value: Expression,
    },
    /// `[ ADD | DROP | MODIFY ] EXPECTATION <expectation>, ...`.
    Expectations {
        action: Option<String>,
        expectations: Vec<DataMetricExpectation>,
    },
    /// `WITHIN GROUP ( <column>, ... ) [ GROUP LIMIT <n> ]`.
    WithinGroup {
        columns: Vec<Expression>,
        limit: Option<Expression>,
    },
    ExecuteAsRole(Identifier),
    /// `FILTER ( [ <condition> ] )`.
    Filter(Option<Expression>),
    /// `SUSPEND` or `RESUME`.
    State(String),
}

/// A data metric function expectation: its name and, except under DROP, its condition.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataMetricExpectation {
    pub name: Identifier,
    pub condition: Option<Expression>,
}

/// Actions for ALTER TABLE
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AlterTableAction {
    DataMetricFunction(DataMetricFunctionAction),
    AddColumn {
        column: ColumnDef,
        if_not_exists: bool,
        position: Option<ColumnPosition>,
        /// Whether the optional COLUMN keyword was written, as in Snowflake's `ADD COLUMN`
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        column_keyword: bool,
        /// The keyword as written when it is a synonym, such as COLUMNS for COLUMN or CHANGE for ALTER
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keyword: Option<String>,
    },
    DropColumn {
        name: Identifier,
        if_exists: bool,
        cascade: bool,
        /// Whether the optional COLUMN keyword was written, as in Snowflake's `DROP COLUMN`
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        column_keyword: bool,
        /// The keyword as written when it is a synonym, such as COLUMNS for COLUMN or CHANGE for ALTER
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keyword: Option<String>,
    },
    RenameColumn {
        old_name: Identifier,
        new_name: Identifier,
        if_exists: bool,
    },
    /// Snowflake: RENAME CONSTRAINT <name> TO <name>
    RenameConstraint {
        old_name: Identifier,
        new_name: Identifier,
    },
    AlterColumn {
        name: Identifier,
        /// Databricks: the nested field path written after `name`, each part with its quoting, when a struct field is altered, such as `f1` in `c1.f1`
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        field_path: Vec<Identifier>,
        action: AlterColumnAction,
        /// Databricks: the comment a `COMMENT` action sets as written when it was a raw string or adjacent strings
        #[serde(default, skip_serializing_if = "Option::is_none")]
        comment_written: Option<Literal>,
        /// Whether this was parsed from MODIFY COLUMN syntax (MySQL)
        #[serde(default)]
        use_modify_keyword: bool,
        /// Snowflake: whether COLUMN was written before the column name
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        column_keyword: bool,
        /// Snowflake: the optional SET, DATA and TYPE words written before the action, e.g. `SET DATA TYPE`
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_words: Option<String>,
        /// The keyword as written when it is a synonym, such as COLUMNS for COLUMN or CHANGE for ALTER
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keyword: Option<String>,
        /// Databricks: the NOT of `SET NOT NULL` or `DROP NOT NULL` as written, when another documented spelling shares this node
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ast(skip)]
        not_written_as: Option<crate::expressions::operators::models::OperatorSpelling>,
    },
    /// MySQL/TiDB `MODIFY [COLUMN]` with a complete replacement column definition.
    ModifyColumn {
        column: ColumnDef,
        if_exists: bool,
        position: Option<ColumnPosition>,
    },
    RenameTable(TableRef),
    AddConstraint(TableConstraint),
    DropConstraint {
        name: Identifier,
        if_exists: bool,
        /// Databricks: whether RESTRICT, the default behaviour, was written
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        restrict: bool,
        /// Databricks: whether CASCADE was written
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cascade: bool,
    },
    /// DROP FOREIGN KEY action (Oracle/MySQL): ALTER TABLE t DROP FOREIGN KEY fk_name
    DropForeignKey {
        name: Identifier,
    },
    /// DROP PARTITION action (Hive/BigQuery)
    DropPartition {
        /// List of partitions to drop (each partition is a list of key=value pairs)
        partitions: Vec<Vec<(Identifier, Expression)>>,
        if_exists: bool,
        /// Databricks: whether PURGE was written
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        purge: bool,
    },
    /// ADD PARTITION action (Hive/Spark)
    AddPartition {
        /// The partition expression
        partition: Expression,
        if_not_exists: bool,
        location: Option<Expression>,
    },
    /// DELETE action (BigQuery): ALTER TABLE t DELETE WHERE condition
    Delete {
        where_clause: Expression,
    },
    /// SWAP WITH action (Snowflake): ALTER TABLE a SWAP WITH b
    SwapWith(TableRef),
    /// SET property action (Snowflake): ALTER TABLE t SET property=value
    SetProperty {
        properties: Vec<(String, Expression)>,
    },
    /// UNSET property action (Snowflake): ALTER TABLE t UNSET property
    UnsetProperty {
        properties: Vec<String>,
        /// Databricks: whether IF EXISTS was written
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        if_exists: bool,
    },
    /// CLUSTER BY action (Snowflake): ALTER TABLE t CLUSTER BY (col1, col2)
    ClusterBy {
        expressions: Vec<Expression>,
    },
    /// SET TAG action (Snowflake): ALTER TABLE t SET TAG key='value'
    SetTag {
        expressions: Vec<(String, Expression)>,
        /// Databricks: the positions of the keys written in backquotes
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        quoted_keys: Vec<usize>,
        /// Databricks: the positions of the keys written as strings
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        string_keys: Vec<usize>,
        /// Databricks: the keys written as a raw string or as adjacent strings, by position, as written
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        written_keys: Vec<(usize, Literal)>,
        /// Databricks: the positions of the values written without the optional `=`
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        without_equals: Vec<usize>,
    },
    /// UNSET TAG action (Snowflake): ALTER TABLE t UNSET TAG key1, key2
    UnsetTag {
        names: Vec<String>,
        /// Databricks: the positions of the names written in backquotes
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        quoted_keys: Vec<usize>,
        /// Databricks: the positions of the names written as strings
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        string_keys: Vec<usize>,
        /// Databricks: the keys written as a raw string or as adjacent strings, by position, as written
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        written_keys: Vec<(usize, Literal)>,
    },
    /// SET with parenthesized options (TSQL): ALTER TABLE t SET (SYSTEM_VERSIONING=ON, ...)
    SetOptions {
        expressions: Vec<Expression>,
    },
    /// ALTER INDEX action (MySQL): ALTER TABLE t ALTER INDEX i VISIBLE/INVISIBLE
    AlterIndex {
        name: Identifier,
        visible: bool,
    },
    /// PostgreSQL: ALTER TABLE t SET LOGGED/UNLOGGED/WITHOUT CLUSTER/WITHOUT OIDS/ACCESS METHOD/TABLESPACE
    SetAttribute {
        attribute: String,
    },
    /// Snowflake: ALTER TABLE t SET STAGE_FILE_FORMAT = (options)
    SetStageFileFormat {
        options: Option<Expression>,
    },
    /// Snowflake: ALTER TABLE t SET STAGE_COPY_OPTIONS = (options)
    SetStageCopyOptions {
        options: Option<Expression>,
    },
    /// Hive/Spark: ADD COLUMNS (col1 TYPE, col2 TYPE) [CASCADE]
    AddColumns {
        columns: Vec<ColumnDef>,
        cascade: bool,
    },
    /// Spark/Databricks: DROP COLUMNS (col1, col2, ...)
    DropColumns {
        names: Vec<Identifier>,
    },
    /// CHANGE [COLUMN] old new [type] [COMMENT '...'] (Hive/MySQL/SingleStore).
    ChangeColumn {
        old_name: Identifier,
        new_name: Identifier,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data_type: Option<DataType>,
        comment: Option<String>,
        /// Databricks: the comment as written when it was a raw string or adjacent strings
        #[serde(default, skip_serializing_if = "Option::is_none")]
        comment_written: Option<Literal>,
        #[serde(default)]
        cascade: bool,
        /// Databricks: `NOT NULL` after the column's type
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        not_null: bool,
        /// Databricks: the NOT of that `NOT NULL` as written, when it is `!`
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ast(skip)]
        not_written_as: Option<crate::expressions::operators::models::OperatorSpelling>,
    },
    /// Redshift ALTER [COMPOUND] SORTKEY AUTO|NONE|(cols).
    AlterSortKey {
        /// AUTO or NONE keyword
        this: Option<String>,
        /// Column list for (col1, col2) syntax
        expressions: Vec<Expression>,
        /// Whether COMPOUND keyword was present
        compound: bool,
    },
    /// Redshift ALTER DISTSTYLE ALL|EVEN|AUTO|KEY [DISTKEY col], or ALTER DISTKEY col.
    AlterDistStyle {
        /// Distribution style: ALL, EVEN, AUTO, or KEY
        style: String,
        /// DISTKEY column (only when style is KEY)
        distkey: Option<Identifier>,
    },
    /// Redshift: ALTER TABLE t SET TABLE PROPERTIES ('a' = '5', 'b' = 'c')
    SetTableProperties {
        properties: Vec<(Expression, Expression)>,
        /// Databricks: the positions in `properties` of values written without the optional `=`
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        without_equals: Vec<usize>,
    },
    /// Databricks: ALTER TABLE t UNSET TBLPROPERTIES [ IF EXISTS ] ( k1 , 'k2' ), each key as written.
    UnsetTableProperties {
        properties: Vec<Expression>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        if_exists: bool,
    },
    /// Redshift: ALTER TABLE t SET LOCATION 's3://bucket/folder/'
    SetLocation {
        location: String,
        /// Databricks: the location as written when it was a raw string or adjacent strings
        #[serde(default, skip_serializing_if = "Option::is_none")]
        location_written: Option<Literal>,
    },
    /// Redshift: ALTER TABLE t SET FILE FORMAT AVRO
    SetFileFormat {
        format: String,
    },
    /// ClickHouse: ALTER TABLE t REPLACE PARTITION expr FROM source_table
    ReplacePartition {
        partition: Expression,
        source: Option<Box<Expression>>,
    },
    /// Set a TiDB-specific table option. `force` is valid for `AUTO_RANDOM_BASE`.
    SetTiDBTableOption {
        option: TiDBTableOption,
        #[serde(default)]
        force: bool,
    },
    /// TiDB `REMOVE TTL`.
    RemoveTiDBTtl {
        #[serde(default)]
        executable_comment: bool,
    },
    /// A maintenance or mutation action with its parsed operands in source order.
    Operation {
        kind: String,
        operands: Vec<Expression>,
    },
    /// Raw SQL for actions the parser does not model.
    Raw {
        sql: String,
    },
    /// DuckDB `DROP [COLUMN] [IF EXISTS] s.f`: a struct field, by its names from the column.
    DropField {
        names: Vec<Identifier>,
        if_exists: bool,
        cascade: bool,
    },
    /// DuckDB `RENAME [COLUMN] s.f TO name`: a struct field, by its names from the column.
    RenameField {
        names: Vec<Identifier>,
        new_name: Identifier,
    },
}

impl AlterTableAction {
    /// `SET TAG` with keys written plainly.
    pub fn set_tag(expressions: Vec<(String, Expression)>) -> Self {
        Self::SetTag {
            expressions,
            quoted_keys: Vec::new(),
            string_keys: Vec::new(),
            written_keys: Vec::new(),
            without_equals: Vec::new(),
        }
    }

    /// `UNSET TAG` with names written plainly.
    pub fn unset_tag(names: Vec<String>) -> Self {
        Self::UnsetTag {
            names,
            quoted_keys: Vec::new(),
            string_keys: Vec::new(),
            written_keys: Vec::new(),
        }
    }
}

/// Actions for ALTER COLUMN
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AlterColumnAction {
    SetDataType {
        data_type: DataType,
        /// USING expression for type conversion (PostgreSQL)
        using: Option<Expression>,
        /// COLLATE clause (TSQL: ALTER COLUMN col TYPE COLLATE collation_name)
        #[serde(default, skip_serializing_if = "Option::is_none")]
        collate: Option<String>,
        /// Snowflake iceberg `RENAME FIELDS`, or a bare `RENAME`, after the type, as written.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rename: Option<String>,
    },
    SetDefault(Expression),
    DropDefault,
    /// Snowflake iceberg: [SET] WRITE DEFAULT <expr>
    SetWriteDefault(Expression),
    /// Snowflake iceberg: DROP WRITE DEFAULT
    DropWriteDefault,
    SetNotNull,
    /// SQLite: SET NOT NULL with an ON CONFLICT clause, its resolution as written
    SetNotNullOnConflict(String),
    DropNotNull,
    /// Set column comment
    Comment(String),
    /// Snowflake: UNSET COMMENT
    UnsetComment,
    /// MySQL: SET VISIBLE
    SetVisible,
    /// MySQL: SET INVISIBLE
    SetInvisible,
}

/// AlterColumn
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlterColumn {
    pub this: Box<Expression>,
    #[serde(default)]
    pub dtype: Option<Box<Expression>>,
    #[serde(default)]
    pub collate: Option<Box<Expression>>,
    #[serde(default)]
    pub using: Option<Box<Expression>>,
    #[serde(default)]
    pub default: Option<Box<Expression>>,
    #[serde(default)]
    pub drop: Option<Box<Expression>>,
    #[serde(default)]
    pub comment: Option<Box<Expression>>,
    #[serde(default)]
    pub allow_null: Option<Box<Expression>>,
    #[serde(default)]
    pub visible: Option<Box<Expression>>,
    #[serde(default)]
    pub rename_to: Option<Box<Expression>>,
}

/// AlterSortKey
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlterSortKey {
    #[serde(default)]
    pub this: Option<Box<Expression>>,
    #[serde(default)]
    pub expressions: Vec<Expression>,
    #[serde(default)]
    pub compound: Option<Box<Expression>>,
}

/// AlterSet
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlterSet {
    #[serde(default)]
    pub expressions: Vec<Expression>,
    #[serde(default)]
    pub option: Option<Box<Expression>>,
    #[serde(default)]
    pub tablespace: Option<Box<Expression>>,
    #[serde(default)]
    pub access_method: Option<Box<Expression>>,
    #[serde(default)]
    pub file_format: Option<Box<Expression>>,
    #[serde(default)]
    pub copy_options: Option<Box<Expression>>,
    #[serde(default)]
    pub tag: Option<Box<Expression>>,
    #[serde(default)]
    pub location: Option<Box<Expression>>,
    #[serde(default)]
    pub serde: Option<Box<Expression>>,
}

/// RenameColumn
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenameColumn {
    pub this: Box<Expression>,
    #[serde(default)]
    pub to: Option<Box<Expression>>,
    #[serde(default)]
    pub exists: bool,
}

/// Comprehension
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Comprehension {
    pub this: Box<Expression>,
    pub expression: Box<Expression>,
    #[serde(default)]
    pub position: Option<Box<Expression>>,
    #[serde(default)]
    pub iterator: Option<Box<Expression>>,
    #[serde(default)]
    pub condition: Option<Box<Expression>>,
}

/// MergeTreeTTLAction
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergeTreeTTLAction {
    pub this: Box<Expression>,
    #[serde(default)]
    pub delete: Option<Box<Expression>>,
    #[serde(default)]
    pub recompress: Option<Box<Expression>>,
    #[serde(default)]
    pub to_disk: Option<Box<Expression>>,
    #[serde(default)]
    pub to_volume: Option<Box<Expression>>,
}

/// MergeTreeTTL
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergeTreeTTL {
    #[serde(default)]
    pub expressions: Vec<Expression>,
    #[serde(default)]
    pub where_: Option<Box<Expression>>,
    #[serde(default)]
    pub group: Option<Box<Expression>>,
    #[serde(default)]
    pub aggregates: Option<Box<Expression>>,
}

/// IndexConstraintOption
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndexConstraintOption {
    #[serde(default)]
    pub key_block_size: Option<Box<Expression>>,
    #[serde(default)]
    pub using: Option<Box<Expression>>,
    #[serde(default)]
    pub parser: Option<Box<Expression>>,
    #[serde(default)]
    pub comment: Option<Box<Expression>>,
    #[serde(default)]
    pub visible: Option<Box<Expression>>,
    #[serde(default)]
    pub engine_attr: Option<Box<Expression>>,
    #[serde(default)]
    pub secondary_engine_attr: Option<Box<Expression>>,
}

/// PeriodForSystemTimeConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PeriodForSystemTimeConstraint {
    pub this: Box<Expression>,
    pub expression: Box<Expression>,
}

/// CaseSpecificColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseSpecificColumnConstraint {
    #[serde(default)]
    pub not_: Option<Box<Expression>>,
}

/// CharacterSetColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharacterSetColumnConstraint {
    pub this: Box<Expression>,
}

/// CheckColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckColumnConstraint {
    pub this: Box<Expression>,
    #[serde(default)]
    pub enforced: Option<Box<Expression>>,
}

/// AssumeColumnConstraint (ClickHouse ASSUME constraint)
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssumeColumnConstraint {
    pub this: Box<Expression>,
}

/// CompressColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompressColumnConstraint {
    #[serde(default)]
    pub this: Option<Box<Expression>>,
}

/// DateFormatColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DateFormatColumnConstraint {
    pub this: Box<Expression>,
}

/// EphemeralColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EphemeralColumnConstraint {
    #[serde(default)]
    pub this: Option<Box<Expression>>,
}

/// WithOperator
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WithOperator {
    pub this: Box<Expression>,
    pub op: String,
}

/// GeneratedAsIdentityColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneratedAsIdentityColumnConstraint {
    #[serde(default)]
    pub this: Option<Box<Expression>>,
    #[serde(default)]
    pub expression: Option<Box<Expression>>,
    #[serde(default)]
    pub on_null: Option<Box<Expression>>,
    #[serde(default)]
    pub start: Option<Box<Expression>>,
    #[serde(default)]
    pub increment: Option<Box<Expression>>,
    #[serde(default)]
    pub minvalue: Option<Box<Expression>>,
    #[serde(default)]
    pub maxvalue: Option<Box<Expression>>,
    #[serde(default)]
    pub cycle: Option<Box<Expression>>,
    #[serde(default)]
    pub order: Option<Box<Expression>>,
}

/// MySQL/TSQL auto-increment column marker.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoIncrementColumnConstraint;

/// CommentColumnConstraint - Column comment marker
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommentColumnConstraint;

/// GeneratedAsRowColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneratedAsRowColumnConstraint {
    #[serde(default)]
    pub start: Option<Box<Expression>>,
    #[serde(default)]
    pub hidden: Option<Box<Expression>>,
}

/// IndexColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndexColumnConstraint {
    #[serde(default)]
    pub this: Option<Box<Expression>>,
    #[serde(default)]
    pub expressions: Vec<Expression>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub index_type: Option<Box<Expression>>,
    #[serde(default)]
    pub options: Vec<Expression>,
    #[serde(default)]
    pub expression: Option<Box<Expression>>,
    #[serde(default)]
    pub granularity: Option<Box<Expression>>,
}

/// MaskingPolicyColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaskingPolicyColumnConstraint {
    pub this: Box<Expression>,
    #[serde(default)]
    pub expressions: Vec<Expression>,
    /// Whether WITH was written before MASKING POLICY
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub with: bool,
}

/// ProjectionPolicyColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectionPolicyColumnConstraint {
    pub this: Box<Expression>,
    /// Whether WITH was written before PROJECTION POLICY
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub with: bool,
}

/// NotNullColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NotNullColumnConstraint {
    #[serde(default)]
    pub allow_null: Option<Box<Expression>>,
}

/// DefaultColumnConstraint - DEFAULT value for a column
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DefaultColumnConstraint {
    pub this: Box<Expression>,
    /// TSQL: DEFAULT value FOR column (table-level default constraint)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_column: Option<Identifier>,
}

/// PrimaryKeyColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrimaryKeyColumnConstraint {
    #[serde(default)]
    pub desc: Option<Box<Expression>>,
    #[serde(default)]
    pub options: Vec<Expression>,
}

/// UniqueColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UniqueColumnConstraint {
    #[serde(default)]
    pub this: Option<Box<Expression>>,
    #[serde(default)]
    pub index_type: Option<Box<Expression>>,
    #[serde(default)]
    pub on_conflict: Option<Box<Expression>>,
    #[serde(default)]
    pub nulls: Option<Box<Expression>>,
    #[serde(default)]
    pub options: Vec<Expression>,
}

/// WatermarkColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WatermarkColumnConstraint {
    pub this: Box<Expression>,
    pub expression: Box<Expression>,
}

/// ComputedColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputedColumnConstraint {
    pub this: Box<Expression>,
    #[serde(default)]
    pub persisted: Option<Box<Expression>>,
    #[serde(default)]
    pub not_null: Option<Box<Expression>>,
    #[serde(default)]
    pub data_type: Option<Box<Expression>>,
}

/// InOutColumnConstraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InOutColumnConstraint {
    #[serde(default)]
    pub input_: Option<Box<Expression>>,
    #[serde(default)]
    pub output: Option<Box<Expression>>,
}

/// PathColumnConstraint - PATH 'xpath' for XMLTABLE/JSON_TABLE columns
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PathColumnConstraint {
    pub this: Box<Expression>,
}

/// Constraint
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Constraint {
    pub this: Box<Expression>,
    #[serde(default)]
    pub expressions: Vec<Expression>,
}
