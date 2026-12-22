//! Data models of expressions types.

use crate::expressions::names::models::Literal;
use serde::Deserialize;
use serde::Serialize;

use crate::expressions::names::models::Identifier;
use crate::expressions::statements::models::VerticaDataType;
use crate::expressions::tree::models::Expression;

/// Struct field with optional OPTIONS clause (BigQuery) and COMMENT (Spark/Databricks)
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructField {
    /// Raw field name or delimited identifier; empty for an anonymous field.
    pub name: String,
    pub data_type: DataType,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Expression>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// Databricks: the comment as written when it was a raw string or adjacent strings
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment_written: Option<Literal>,
    /// Databricks: the COLLATE written after a string field's type
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collation: Option<Box<Identifier>>,
    /// Databricks: whether the optional `:` was written between the field's name and type
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub colon: bool,
    /// Snowflake: whether the name was a quoted identifier; `name` then holds it without the quotes
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quoted: bool,
}

impl StructField {
    /// Create a new struct field without options
    pub fn new(name: String, data_type: DataType) -> Self {
        Self {
            comment_written: None,
            name,
            data_type,
            options: Vec::new(),
            comment: None,
            collation: None,
            colon: false,
            quoted: false,
        }
    }

    /// Create a new struct field with options
    pub fn with_options(name: String, data_type: DataType, options: Vec<Expression>) -> Self {
        Self {
            comment_written: None,
            name,
            data_type,
            options,
            comment: None,
            collation: None,
            colon: false,
            quoted: false,
        }
    }

    /// Create a new struct field with options and comment
    pub fn with_options_and_comment(
        name: String,
        data_type: DataType,
        options: Vec<Expression>,
        comment: Option<String>,
    ) -> Self {
        Self {
            comment_written: None,
            name,
            data_type,
            options,
            comment,
            collation: None,
            colon: false,
            quoted: false,
        }
    }
}

/// Oracle data types the generic [`DataType`] cannot hold losslessly, such as negative scales.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "oracle_data_type", rename_all = "snake_case")]
pub enum OracleDataType {
    Number {
        precision: Option<u32>,
        scale: Option<i32>,
    },
    BinaryFloat,
    BinaryDouble,
    Float {
        precision: Option<u32>,
    },
    Character {
        kind: OracleCharacterKind,
        length: Option<u32>,
        semantics: Option<OracleCharacterLengthSemantics>,
    },
    Date,
    Timestamp {
        precision: Option<u32>,
        timezone: OracleTimestampTimeZone,
    },
    IntervalYearToMonth {
        year_precision: Option<u32>,
    },
    IntervalDayToSecond {
        day_precision: Option<u32>,
        fractional_seconds_precision: Option<u32>,
    },
    Clob {
        national: bool,
    },
    Blob,
    Raw {
        length: Option<u32>,
    },
    Long {
        raw: bool,
    },
    RowId,
}

#[derive(sqlbabel_derive::AstNode, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OracleCharacterKind {
    Char,
    VarChar,
    NChar,
    NVarChar,
}

#[derive(sqlbabel_derive::AstNode, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OracleCharacterLengthSemantics {
    Byte,
    Char,
}

#[derive(sqlbabel_derive::AstNode, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OracleTimestampTimeZone {
    None,
    WithTimeZone,
    WithLocalTimeZone,
}

/// The column types of a `TABLE(...)` argument type, kept apart so `DataType`'s traversal frame stays small.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableArgumentType {
    pub column_types: Vec<DataType>,
}

/// A synonym written for a type's name, which the tree keeps as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum TypeSpelling {
    /// `BYTE` for `TINYINT`.
    Byte,
    /// `SHORT` for `SMALLINT`.
    Short,
    /// `LONG` for `BIGINT`.
    Long,
    /// `DEC` for `DECIMAL`.
    Dec,
    /// `NUMERIC` for `DECIMAL`.
    Numeric,
    /// DuckDB: `INT1` for `TINYINT`.
    Int1,
    /// DuckDB: `INT2` for `SMALLINT`.
    Int2,
    /// DuckDB: `INT4` for `INT`.
    Int4,
    /// DuckDB: `INT8` for `BIGINT`.
    Int8,
    /// DuckDB: `INT16` for `SMALLINT`.
    Int16,
    /// DuckDB: `INT32` for `INT`.
    Int32,
    /// DuckDB: `INT64` for `BIGINT`.
    Int64,
    /// DuckDB: `SIGNED` for `INT`.
    Signed,
    /// DuckDB: `INT128` for `HUGEINT`.
    Int128,
    /// DuckDB: `UINT8` for `UTINYINT`.
    UInt8,
    /// DuckDB: `UINT16` for `USMALLINT`.
    UInt16,
    /// DuckDB: `UINT32` for `UINTEGER`.
    UInt32,
    /// DuckDB: `UINT64` for `UBIGINT`.
    UInt64,
    /// DuckDB: `UINT128` for `UHUGEINT`.
    UInt128,
    /// `TIMESTAMP_LTZ` for `TIMESTAMP`.
    #[serde(rename = "TIMESTAMP_LTZ")]
    TimestampLtz,
    /// Databricks: `WITHOUT TIME ZONE` written after `TIMESTAMP` or `TIME`.
    #[serde(rename = "WITHOUT TIME ZONE")]
    WithoutTimeZone,
    /// Databricks: `WITH LOCAL TIME ZONE` written after `TIMESTAMP`.
    #[serde(rename = "WITH LOCAL TIME ZONE")]
    WithLocalTimeZone,
}

/// Every data type the parser recognizes, standard and dialect-specific.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "data_type", rename_all = "snake_case")]
pub enum DataType {
    Vertica {
        #[serde(
            serialize_with = "crate::expressions::tree::main::_serialize_on_grown_stack::serialize_on_grown_stack"
        )]
        vertica_type: Box<VerticaDataType>,
    },
    Boolean,
    TinyInt {
        length: Option<u32>,
        /// The synonym written for the type's name, such as LONG for BIGINT
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ast(skip)]
        spelling: Option<TypeSpelling>,
    },
    SmallInt {
        length: Option<u32>,
        /// The synonym written for the type's name, such as LONG for BIGINT
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ast(skip)]
        spelling: Option<TypeSpelling>,
    },
    /// INT with optional length; `integer_spelling` records an `INTEGER` spelling.
    Int {
        length: Option<u32>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        integer_spelling: bool,
        /// DuckDB: another synonym written for the type's name, such as INT32
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ast(skip)]
        spelling: Option<TypeSpelling>,
    },
    BigInt {
        length: Option<u32>,
        /// The synonym written for the type's name, such as LONG for BIGINT
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ast(skip)]
        spelling: Option<TypeSpelling>,
    },
    /// Signed 128-bit integer (DuckDB HUGEINT, ClickHouse Int128, StarRocks LARGEINT).
    Int128 {
        /// DuckDB: the alias written instead of the type's name
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ast(skip)]
        spelling: Option<TypeSpelling>,
    },
    /// Unsigned 8-bit integer (DuckDB UTINYINT, ClickHouse UInt8).
    #[serde(rename = "uint8")]
    UInt8 {
        /// DuckDB: the alias written instead of the type's name
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ast(skip)]
        spelling: Option<TypeSpelling>,
    },
    /// Unsigned 16-bit integer (DuckDB USMALLINT, ClickHouse UInt16).
    #[serde(rename = "uint16")]
    UInt16 {
        /// DuckDB: the alias written instead of the type's name
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ast(skip)]
        spelling: Option<TypeSpelling>,
    },
    /// Unsigned 32-bit integer (DuckDB UINTEGER, ClickHouse UInt32).
    #[serde(rename = "uint32")]
    UInt32 {
        /// DuckDB: the alias written instead of the type's name
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ast(skip)]
        spelling: Option<TypeSpelling>,
    },
    /// Unsigned 64-bit integer (DuckDB UBIGINT, ClickHouse UInt64).
    #[serde(rename = "uint64")]
    UInt64 {
        /// DuckDB: the alias written instead of the type's name
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ast(skip)]
        spelling: Option<TypeSpelling>,
    },
    /// Unsigned 128-bit integer (DuckDB UHUGEINT, ClickHouse UInt128).
    #[serde(rename = "uint128")]
    UInt128 {
        /// DuckDB: the alias written instead of the type's name
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ast(skip)]
        spelling: Option<TypeSpelling>,
    },
    /// FLOAT with optional precision and scale; `real_spelling` records a `REAL` spelling.
    Float {
        precision: Option<u32>,
        scale: Option<u32>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        real_spelling: bool,
    },
    Double {
        precision: Option<u32>,
        scale: Option<u32>,
    },
    Decimal {
        precision: Option<u32>,
        scale: Option<u32>,
        /// The synonym written for the type's name, such as LONG for BIGINT
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ast(skip)]
        spelling: Option<TypeSpelling>,
        /// DuckDB: `( )` was written with no width
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        empty_parens: bool,
        /// DuckDB: a comma was written after the width with no scale, as in `DECIMAL(10,)`
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        empty_scale: bool,
    },
    /// Structured Oracle data type retained until the target dialect is known.
    Oracle {
        oracle_type: OracleDataType,
    },

    /// A ClickHouse type kept as written, whose family the common types cannot hold.
    #[serde(rename = "clickhouse")]
    ClickHouse {
        #[serde(
            serialize_with = "crate::expressions::tree::main::_serialize_on_grown_stack::serialize_on_grown_stack"
        )]
        clickhouse_type: Box<ClickHouseDataType>,
    },
    /// A HANA type whose domain or syntax is not represented by a common type.
    Hana {
        hana_type: HanaDataType,
    },

    /// CHAR with optional length; `empty_length` records Snowflake's empty parentheses, `CHAR ( )`.
    Char {
        length: Option<u32>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        empty_length: bool,
    },
    /// VARCHAR with optional length; `parenthesized_length` records Hive's `VARCHAR((50))`.
    VarChar {
        length: Option<u32>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        parenthesized_length: bool,
    },
    /// String type with optional max length (BigQuery STRING(n))
    String {
        length: Option<u32>,
    },
    Text,
    /// TEXT with optional length: TEXT(n) - used by MySQL, SQLite, DuckDB, etc.
    TextWithLength {
        length: u32,
    },

    Binary {
        length: Option<u32>,
    },
    VarBinary {
        length: Option<u32>,
    },
    Blob,

    Bit {
        length: Option<u32>,
    },
    VarBit {
        length: Option<u32>,
    },

    Date,
    Time {
        precision: Option<u32>,
        #[serde(default)]
        timezone: bool,
        /// Databricks: the WITHOUT TIME ZONE written after the type's name
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ast(skip)]
        spelling: Option<TypeSpelling>,
    },
    Timestamp {
        precision: Option<u32>,
        timezone: bool,
        /// The synonym written for the type's name, such as TIMESTAMP_LTZ for TIMESTAMP
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ast(skip)]
        spelling: Option<TypeSpelling>,
    },
    Interval {
        unit: Option<String>,
        /// For range intervals like INTERVAL DAY TO HOUR
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
    },

    Json,
    JsonB,

    Uuid,

    Array {
        #[serde(
            serialize_with = "crate::expressions::tree::main::_serialize_on_grown_stack::serialize_on_grown_stack"
        )]
        element_type: Box<DataType>,
        /// Optional dimension size for PostgreSQL (e.g., [3] in INT[3])
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dimension: Option<u32>,
    },

    /// BigQuery: `RANGE<T>`, a range of DATE, DATETIME or TIMESTAMP values.
    Range {
        #[serde(
            serialize_with = "crate::expressions::tree::main::_serialize_on_grown_stack::serialize_on_grown_stack"
        )]
        element_type: Box<DataType>,
    },

    /// Materialize postfix LIST type, such as `INT LIST`.
    List {
        #[serde(
            serialize_with = "crate::expressions::tree::main::_serialize_on_grown_stack::serialize_on_grown_stack"
        )]
        element_type: Box<DataType>,
    },

    Struct {
        #[serde(
            serialize_with = "crate::expressions::tree::main::_serialize_on_grown_stack::serialize_on_grown_stack"
        )]
        fields: Vec<StructField>,
        nested: bool,
    },
    Map {
        #[serde(
            serialize_with = "crate::expressions::tree::main::_serialize_on_grown_stack::serialize_on_grown_stack"
        )]
        key_type: Box<DataType>,
        #[serde(
            serialize_with = "crate::expressions::tree::main::_serialize_on_grown_stack::serialize_on_grown_stack"
        )]
        value_type: Box<DataType>,
    },

    Enum {
        values: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        assignments: Vec<Option<String>>,
    },

    Set {
        values: Vec<String>,
    },

    Union {
        #[serde(
            serialize_with = "crate::expressions::tree::main::_serialize_on_grown_stack::serialize_on_grown_stack"
        )]
        fields: Vec<(String, DataType)>,
        /// DuckDB: whether each member name was a quoted identifier, parallel to `fields`; empty when none was
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        fields_quoted: Vec<bool>,
    },

    Vector {
        #[serde(default)]
        #[serde(
            serialize_with = "crate::expressions::tree::main::_serialize_on_grown_stack::serialize_on_grown_stack"
        )]
        element_type: Option<Box<DataType>>,
        dimension: Option<u32>,
    },

    Object {
        #[serde(
            serialize_with = "crate::expressions::tree::main::_serialize_on_grown_stack::serialize_on_grown_stack"
        )]
        fields: Vec<(String, DataType, bool)>,
        modifier: Option<String>,
    },

    Nullable {
        #[serde(
            serialize_with = "crate::expressions::tree::main::_serialize_on_grown_stack::serialize_on_grown_stack"
        )]
        inner: Box<DataType>,
    },

    /// An element or value type declared NOT NULL, as in Snowflake's `ARRAY ( INT NOT NULL )`.
    NotNull {
        #[serde(
            serialize_with = "crate::expressions::tree::main::_serialize_on_grown_stack::serialize_on_grown_stack"
        )]
        inner: Box<DataType>,
    },

    Custom {
        name: String,
    },

    /// A non-built-in type name written quoted or with arguments, keeping its quoting and arguments.
    UserDefined {
        name: Box<Identifier>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        arguments: Vec<Identifier>,
    },

    /// A type kept as written with its parameters in fields, as `NUMBER(9, 2)` or `NCHAR VARYING(5)`.
    Named {
        /// The type name as written, upper-cased, such as `NUMBER` or `NCHAR VARYING`.
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        precision: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scale: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        length: Option<u32>,
    },

    /// A table argument's type in a data metric function signature, such as Snowflake's `TABLE(INT, VARCHAR)`.
    Table(TableArgumentType),

    Geometry {
        subtype: Option<String>,
        srid: Option<u32>,
        /// DuckDB: the coordinate reference system written as `GEOMETRY ( 'crs' )`
        #[serde(default, skip_serializing_if = "Option::is_none")]
        crs: Option<String>,
    },
    Geography {
        subtype: Option<String>,
        srid: Option<u32>,
    },

    CharacterSet {
        name: String,
    },

    Unknown,
}

/// A ClickHouse type: its name as written (families are case-sensitive), suffix words and arguments.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClickHouseDataType {
    /// The family's name as written, with its case, such as `LowCardinality` or `INT`.
    pub name: String,
    /// The words written after the name, such as `PRECISION`, `UNSIGNED` or `CHARACTER LARGE OBJECT`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<String>,
    /// The display width written after an integer name, the `11` of `INT(11)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_width: Option<String>,
    /// The arguments in brackets: none when no brackets are written, empty for `DateTime()`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Vec<ClickHouseTypeArgument>>,
}

/// One argument of a ClickHouse type.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "argument", rename_all = "snake_case")]
pub enum ClickHouseTypeArgument {
    /// A nested type, as `LowCardinality(String)` or a `Variant` member.
    Type {
        #[serde(
            serialize_with = "crate::expressions::tree::main::_serialize_on_grown_stack::serialize_on_grown_stack"
        )]
        data_type: Box<DataType>,
    },
    /// A named element with its type, as `Nested(n1 Int32)`.
    Field {
        name: Identifier,
        #[serde(
            serialize_with = "crate::expressions::tree::main::_serialize_on_grown_stack::serialize_on_grown_stack"
        )]
        data_type: Box<DataType>,
    },
    /// A literal, as a precision, a scale, a time zone or `FixedString`'s length.
    Value { value: Expression },
    /// An enum element: its label and, when written, its value.
    EnumElement {
        label: Expression,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<Expression>,
    },
    /// An aggregate function, as the `sum` or `quantiles(0.5)` of `AggregateFunction`.
    Function { function: Expression },
    /// A setting written `name = value`, as `max_types = 8` or JSON's `max_dynamic_paths = 10`.
    Setting {
        name: Vec<Identifier>,
        value: Expression,
    },
    /// A JSON path with its type hint, as `a.b UInt32`.
    TypedPath {
        segments: Vec<Identifier>,
        #[serde(
            serialize_with = "crate::expressions::tree::main::_serialize_on_grown_stack::serialize_on_grown_stack"
        )]
        data_type: Box<DataType>,
    },
    /// A JSON path to skip, as `SKIP a.b`.
    Skip { segments: Vec<Identifier> },
    /// A JSON path pattern to skip, as `SKIP REGEXP 'a.*'`.
    SkipRegexp { pattern: String },
}

/// Source-specific HANA type, retained until a target is selected.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HanaDataType {
    pub name: String,
    pub parameters: Vec<u32>,
}

impl ClickHouseTypeArgument {
    /// The type this argument holds, when it holds one.
    pub fn data_type(&self) -> Option<&DataType> {
        match self {
            ClickHouseTypeArgument::Type { data_type }
            | ClickHouseTypeArgument::Field { data_type, .. }
            | ClickHouseTypeArgument::TypedPath { data_type, .. } => Some(data_type),
            _ => None,
        }
    }
}

impl DataType {
    /// The longest chain of types nested inside this one: 0 for `INT`, 2 for `INT[][]`.
    pub fn nesting_depth(&self) -> usize {
        let mut deepest = 0;
        let mut pending: Vec<(&DataType, usize)> = vec![(self, 0)];
        while let Some((data_type, depth)) = pending.pop() {
            deepest = deepest.max(depth);
            let next = depth + 1;
            match data_type {
                DataType::Array { element_type, .. }
                | DataType::List { element_type }
                | DataType::Range { element_type }
                | DataType::Vector {
                    element_type: Some(element_type),
                    ..
                }
                | DataType::Nullable {
                    inner: element_type,
                }
                | DataType::NotNull {
                    inner: element_type,
                } => pending.push((element_type, next)),
                DataType::Map {
                    key_type,
                    value_type,
                } => pending.extend([(key_type.as_ref(), next), (value_type.as_ref(), next)]),
                DataType::Struct { fields, .. } => {
                    pending.extend(fields.iter().map(|field| (&field.data_type, next)));
                }
                DataType::Object { fields, .. } => {
                    pending.extend(fields.iter().map(|(_, field, _)| (field, next)));
                }
                DataType::Table(table) => {
                    pending.extend(
                        table
                            .column_types
                            .iter()
                            .map(|column_type| (column_type, next)),
                    );
                }
                DataType::Union { fields, .. } => {
                    pending.extend(fields.iter().map(|(_, field)| (field, next)));
                }
                DataType::ClickHouse { clickhouse_type } => {
                    pending.extend(
                        clickhouse_type
                            .arguments
                            .iter()
                            .flatten()
                            .filter_map(ClickHouseTypeArgument::data_type)
                            .map(|argument| (argument, next)),
                    );
                }
                DataType::Vertica { vertica_type } => match vertica_type.as_ref() {
                    VerticaDataType::Array { element_type, .. }
                    | VerticaDataType::Set { element_type, .. } => {
                        pending.push((element_type, next));
                    }
                    VerticaDataType::Row { fields } => {
                        pending.extend(fields.iter().map(|field| (&field.data_type, next)));
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        deepest
    }

    /// Whether this type is [`DataType::Unknown`] or has an unknown part, as `ARRAY<UNKNOWN>`.
    pub fn contains_unknown(&self) -> bool {
        match self {
            DataType::Unknown => true,
            DataType::Array { element_type, .. }
            | DataType::List { element_type }
            | DataType::Range { element_type } => element_type.contains_unknown(),
            DataType::Nullable { inner } | DataType::NotNull { inner } => inner.contains_unknown(),
            DataType::Map {
                key_type,
                value_type,
            } => key_type.contains_unknown() || value_type.contains_unknown(),
            DataType::Struct { fields, .. } => fields
                .iter()
                .any(|field| field.data_type.contains_unknown()),
            DataType::Object { fields, .. } => fields.iter().any(|(_, t, _)| t.contains_unknown()),
            DataType::Union { fields, .. } => fields.iter().any(|(_, t)| t.contains_unknown()),
            DataType::Vector { element_type, .. } => element_type
                .as_deref()
                .is_some_and(DataType::contains_unknown),
            _ => false,
        }
    }

    /// Whether `refined` fills this type's unknown parts without changing its shape.
    pub fn is_refined_by(&self, refined: &DataType) -> bool {
        self.contains_unknown() && self.matches_shape_of(refined)
    }

    pub(crate) fn matches_shape_of(&self, refined: &DataType) -> bool {
        if !self.contains_unknown() {
            return self == refined;
        }
        match (self, refined) {
            (DataType::Unknown, _) => true,
            (DataType::Nullable { inner } | DataType::NotNull { inner }, other) => {
                inner.matches_shape_of(other)
            }
            (this, DataType::Nullable { inner } | DataType::NotNull { inner }) => {
                this.matches_shape_of(inner)
            }
            (
                DataType::Array { element_type, .. } | DataType::List { element_type },
                DataType::Array {
                    element_type: other,
                    ..
                }
                | DataType::List {
                    element_type: other,
                },
            ) => element_type.matches_shape_of(other),
            (
                DataType::Map {
                    key_type,
                    value_type,
                },
                DataType::Map {
                    key_type: other_key,
                    value_type: other_value,
                },
            ) => key_type.matches_shape_of(other_key) && value_type.matches_shape_of(other_value),
            (DataType::Struct { fields, .. }, DataType::Struct { fields: other, .. }) => {
                fields.len() == other.len()
                    && fields.iter().zip(other).all(|(field, other)| {
                        field.name.eq_ignore_ascii_case(&other.name)
                            && field.data_type.matches_shape_of(&other.data_type)
                    })
            }
            _ => false,
        }
    }

    /// [`DataType::Unknown`], the type of a column written without one.
    pub fn unknown() -> DataType {
        DataType::Unknown
    }

    /// Whether this is [`DataType::Unknown`] itself.
    pub fn is_unknown(&self) -> bool {
        matches!(self, DataType::Unknown)
    }

    /// A [`DataType::Named`] or [`DataType::UserDefined`] type as the variant or custom name it denotes.
    pub fn unnamed(&self) -> Option<DataType> {
        if let DataType::UserDefined { name, arguments } = self {
            let written = |identifier: &Identifier| match identifier.quoted {
                true => format!("\"{}\"", identifier.name),
                false => identifier.name.clone(),
            };
            let name = match arguments.is_empty() {
                true => written(name),
                false => format!(
                    "{}({})",
                    written(name),
                    arguments
                        .iter()
                        .map(written)
                        .collect::<Vec<String>>()
                        .join(", ")
                ),
            };
            return Some(DataType::Custom { name });
        }
        let DataType::Named {
            name,
            precision,
            scale,
            length,
        } = self
        else {
            return None;
        };
        let base = match name.as_str() {
            "NCHAR VARYING" => {
                return Some(DataType::VarChar {
                    length: *length,
                    parenthesized_length: false,
                });
            }
            "TIMESTAMP_LTZ" | "TIMESTAMPLTZ" | "TIMESTAMP WITH LOCAL TIME ZONE" => "TIMESTAMPLTZ",
            "TIMESTAMP_NTZ" | "TIMESTAMPNTZ" | "TIMESTAMP WITHOUT TIME ZONE" => "TIMESTAMPNTZ",
            other => other,
        };
        let parameters: Vec<String> = [precision, scale, length]
            .into_iter()
            .flatten()
            .map(u32::to_string)
            .collect();
        let name = match parameters.is_empty() {
            true => base.to_owned(),
            false => format!("{base}({})", parameters.join(", ")),
        };
        Some(DataType::Custom { name })
    }

    /// Canonical unsigned type names and their bit-width aliases.
    pub fn from_unsigned_name(name: &str) -> Option<Self> {
        match name.to_ascii_uppercase().as_str() {
            "UTINYINT" | "UINT8" => Some(Self::UInt8 { spelling: None }),
            "USMALLINT" | "UINT16" => Some(Self::UInt16 { spelling: None }),
            "UINTEGER" | "UINT32" => Some(Self::UInt32 { spelling: None }),
            "UBIGINT" | "UINT64" => Some(Self::UInt64 { spelling: None }),
            "UHUGEINT" | "UINT128" => Some(Self::UInt128 { spelling: None }),
            _ => None,
        }
    }
}

/// Array expression
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Array {
    pub expressions: Vec<Expression>,
    /// Inferred array data type from type annotation
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ast(skip)]
    pub inferred_type: Option<DataType>,
}

/// Struct expression
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Struct {
    pub fields: Vec<(Option<String>, Expression)>,
}

/// Tuple expression
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tuple {
    pub expressions: Vec<Expression>,
}

/// Interval expression
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Interval {
    /// The value expression (e.g., '1', 5, column_ref)
    pub this: Option<Expression>,
    /// The unit specification (optional - can be None, a simple unit, a span, or an expression)
    pub unit: Option<IntervalUnitSpec>,
}

/// Specification for interval unit - can be a simple unit, a span (HOUR TO SECOND), or an expression
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IntervalUnitSpec {
    /// Simple interval unit (YEAR, MONTH, DAY, etc.)
    Simple {
        unit: IntervalUnit,
        /// Whether to use plural form (e.g., DAYS vs DAY)
        use_plural: bool,
    },
    /// Interval span (e.g., HOUR TO SECOND)
    Span(IntervalSpan),
    /// Oracle interval span over expressions, such as `DAY(9) TO SECOND(3)`.
    ExprSpan(IntervalSpanExpr),
    /// Expression as unit (e.g., CURRENT_DATE, CAST(GETDATE() AS DATE))
    Expr(Box<Expression>),
    /// Snowflake qualifier with a field precision, such as `YEAR(9) TO MONTH` or `DAY TO SECOND(3)`.
    Qualifier(IntervalQualifier),
}

/// Snowflake interval qualifier: fields with their leading and fractional seconds precisions.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntervalQualifier {
    /// Leading field (e.g., DAY)
    pub this: IntervalUnit,
    /// Leading field precision, as 9 in `DAY(9)`
    pub leading_precision: Option<u32>,
    /// Trailing field after TO (e.g., SECOND)
    pub expression: Option<IntervalUnit>,
    /// Fractional seconds precision, as 3 in `DAY TO SECOND(3)`
    pub fractional_precision: Option<u32>,
}

/// Interval span for ranges like HOUR TO SECOND
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntervalSpan {
    /// Start unit (e.g., HOUR)
    pub this: IntervalUnit,
    /// End unit (e.g., SECOND)
    pub expression: IntervalUnit,
}

/// Oracle interval span whose units are expressions with optional precision.
#[derive(sqlbabel_derive::AstNode, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntervalSpanExpr {
    /// Start unit expression (e.g., Var("DAY") or Anonymous("DAY", [9]))
    pub this: Box<Expression>,
    /// End unit expression (e.g., Var("SECOND") or Anonymous("SECOND", [3]))
    pub expression: Box<Expression>,
}

#[derive(sqlbabel_derive::AstNode, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IntervalUnit {
    Year,
    Quarter,
    Month,
    Week,
    Day,
    Hour,
    Minute,
    Second,
    Millisecond,
    Microsecond,
    Nanosecond,
}
