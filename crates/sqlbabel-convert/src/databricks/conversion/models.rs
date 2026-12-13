//! Databricks conversion results and the types conversion tracks.

use serde::Serialize;
use sqlbabel_diagnostics::provenance::models::Provenance;

/// A Databricks SQL type a converted value is known to have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Hash)]
#[serde(rename_all = "snake_case")]
pub enum DatabricksType {
    /// `BOOLEAN`.
    Boolean,
    /// `TINYINT`, a signed 8-bit integer.
    TinyInt,
    /// `SMALLINT`, a signed 16-bit integer.
    SmallInt,
    /// `INT`, a signed 32-bit integer.
    Int,
    /// `BIGINT`, a signed 64-bit integer.
    BigInt,
    /// `FLOAT`, a 4-byte float.
    Float,
    /// `DOUBLE`, an 8-byte float.
    Double,
    /// `DECIMAL(p, s)`.
    Decimal {
        /// Total digits, 1 to 38.
        precision: u8,
        /// Digits after the point.
        scale: u8,
    },
    /// `STRING`.
    String,
    /// `STRING COLLATE UTF8_LCASE`: a column created in a schema whose default collation is UTF8_LCASE, which compares by its lower case.
    LowerCaseString,
    /// `STRING COLLATE UTF8_BINARY`: a string given the default collation explicitly, which compares byte by byte as a plain STRING does but keeps the collation in its type.
    BinaryString,
    /// `BINARY`, a byte string.
    Binary,
    /// `DATE`.
    Date,
    /// `TIMESTAMP`, an instant shown in the session time zone, pinned to UTC.
    Timestamp,
    /// `TIMESTAMP_NTZ`, a wall-clock time without a zone.
    TimestampNtz,
    /// `TIME(6)`, a time of day to the microsecond.
    Time,
    /// `TIME(p)` with `p` fraction digits below microseconds, held as a DuckDB TIME whose digits past `p` are zero.
    CoarseTime(u8),
    /// `INTERVAL start [TO end]` of DAY, HOUR, MINUTE and SECOND, held as a BIGINT count of microseconds.
    DayTimeInterval {
        /// The leading field.
        start: IntervalField,
        /// The trailing field, `start` itself when the qualifier names one.
        end: IntervalField,
    },
    /// `INTERVAL start [TO end]` of YEAR and MONTH, held as an INTEGER count of months.
    YearMonthInterval {
        /// The leading field.
        start: IntervalField,
        /// The trailing field, `start` itself when the qualifier names one.
        end: IntervalField,
    },
    /// `INTERVAL`, Databricks's calendar interval of months, days and microseconds, held as a DuckDB INTERVAL; it has no order.
    CalendarInterval,
    /// The type of a bare `NULL`, `VOID`.
    Null,
    /// `ARRAY<T>` of a scalar element type.
    Array(Element),
    /// `ARRAY<STRUCT<name: T, ...>>` of structs whose fields are not nested, made only by [`DatabricksType::struct_array`].
    StructArray(&'static [StructField]),
    /// `ARRAY<ARRAY<T>>` of an integer, BOOLEAN or STRING element type, or VOID for `array(array())`, made only by [`DatabricksType::nested_array`].
    NestedArray(Element),
    /// `MAP<K, V>` of scalar key and value types, its entries in insertion order.
    Map(Element, Element),
    /// `STRUCT<name: T, ...>`, its fields in declared order; each distinct shape is interned once.
    Struct(&'static [StructField]),
    /// `VARIANT`, held as DuckDB `JSON` that the JSON guards checked both engines read alike.
    Variant,
    /// `GEOMETRY(srid)`, a planar shape held as DuckDB's core `GEOMETRY`; `None` is `GEOMETRY(ANY)`, whose values the conversions make only with SRID 0.
    Geometry(Option<u32>),
    /// `GEOGRAPHY(srid)`, a shape on the sphere held as DuckDB's core `GEOMETRY`, only read and written; `None` is `GEOGRAPHY(ANY)`, whose values the conversions make only with SRID 4326.
    Geography(Option<u32>),
}

/// One field of a `STRUCT` type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct StructField {
    /// The field name, as Databricks keeps it.
    pub name: &'static str,
    /// The field type.
    pub data_type: DatabricksType,
}

/// A field of an interval qualifier, widest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Hash)]
#[serde(rename_all = "snake_case")]
pub enum IntervalField {
    /// `YEAR`.
    Year,
    /// `MONTH`.
    Month,
    /// `DAY`.
    Day,
    /// `HOUR`.
    Hour,
    /// `MINUTE`.
    Minute,
    /// `SECOND`.
    Second,
}

impl IntervalField {
    /// The field's keyword, such as `DAY`.
    pub fn keyword(self) -> &'static str {
        match self {
            Self::Year => "YEAR",
            Self::Month => "MONTH",
            Self::Day => "DAY",
            Self::Hour => "HOUR",
            Self::Minute => "MINUTE",
            Self::Second => "SECOND",
        }
    }

    /// The field a keyword such as `DAY` names, in any case.
    pub fn named(keyword: &str) -> Option<Self> {
        [
            Self::Year,
            Self::Month,
            Self::Day,
            Self::Hour,
            Self::Minute,
            Self::Second,
        ]
        .into_iter()
        .find(|field| field.keyword().eq_ignore_ascii_case(keyword))
    }

    /// The qualifier `start TO end` as Databricks writes it, one keyword when both are the same field.
    pub fn qualifier(start: Self, end: Self) -> String {
        match start == end {
            true => start.keyword().to_owned(),
            false => format!("{} TO {}", start.keyword(), end.keyword()),
        }
    }
}

/// The element types an array conversion handles; FLOAT and DOUBLE ones are never compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Element {
    /// `BOOLEAN`.
    Boolean,
    /// `TINYINT`.
    TinyInt,
    /// `SMALLINT`.
    SmallInt,
    /// `INT`.
    Int,
    /// `BIGINT`.
    BigInt,
    /// `STRING`.
    String,
    /// `FLOAT`.
    Float,
    /// `DOUBLE`.
    Double,
    /// `DECIMAL(precision, scale)`, which no rule writes as text, since Java may write it in scientific notation.
    Decimal {
        /// Total digits, 1 to 38.
        precision: u8,
        /// Digits after the point.
        scale: u8,
    },
    /// The elements of `array()` or `array(NULL)`, `VOID`.
    Null,
}

impl Element {
    /// The scalar type of the elements.
    pub fn scalar(self) -> DatabricksType {
        match self {
            Self::Boolean => DatabricksType::Boolean,
            Self::TinyInt => DatabricksType::TinyInt,
            Self::SmallInt => DatabricksType::SmallInt,
            Self::Int => DatabricksType::Int,
            Self::BigInt => DatabricksType::BigInt,
            Self::String => DatabricksType::String,
            Self::Float => DatabricksType::Float,
            Self::Double => DatabricksType::Double,
            Self::Decimal { precision, scale } => DatabricksType::Decimal { precision, scale },
            Self::Null => DatabricksType::Null,
        }
    }

    /// Whether the elements are FLOAT or DOUBLE, which no rule compares, sorts or dedups.
    pub fn is_float(self) -> bool {
        matches!(self, Self::Float | Self::Double)
    }

    /// The element type holding values of `data_type`, `None` for a type arrays do not hold here.
    pub fn of(data_type: DatabricksType) -> Option<Self> {
        match data_type {
            DatabricksType::Boolean => Some(Self::Boolean),
            DatabricksType::TinyInt => Some(Self::TinyInt),
            DatabricksType::SmallInt => Some(Self::SmallInt),
            DatabricksType::Int => Some(Self::Int),
            DatabricksType::BigInt => Some(Self::BigInt),
            DatabricksType::String => Some(Self::String),
            DatabricksType::Float => Some(Self::Float),
            DatabricksType::Double => Some(Self::Double),
            DatabricksType::Decimal { precision, scale } => {
                Some(Self::Decimal { precision, scale })
            }
            DatabricksType::Null => Some(Self::Null),
            _ => None,
        }
    }
}

impl DatabricksType {
    /// The DuckDB type holding the same values.
    pub fn duckdb_name(self) -> String {
        match self {
            Self::Boolean => "BOOLEAN".to_owned(),
            Self::TinyInt => "TINYINT".to_owned(),
            Self::SmallInt => "SMALLINT".to_owned(),
            Self::Int => "INTEGER".to_owned(),
            Self::BigInt => "BIGINT".to_owned(),
            Self::Float => "FLOAT".to_owned(),
            Self::Double => "DOUBLE".to_owned(),
            Self::Decimal { precision, scale } => format!("DECIMAL({precision}, {scale})"),
            Self::String | Self::LowerCaseString | Self::BinaryString => "VARCHAR".to_owned(),
            Self::Binary => "BLOB".to_owned(),
            Self::Date => "DATE".to_owned(),
            Self::Timestamp => "TIMESTAMPTZ".to_owned(),
            Self::TimestampNtz => "TIMESTAMP".to_owned(),
            Self::Time | Self::CoarseTime(_) => "TIME".to_owned(),
            Self::DayTimeInterval { .. } => "BIGINT".to_owned(),
            Self::YearMonthInterval { .. } => "INTEGER".to_owned(),
            Self::CalendarInterval => "INTERVAL".to_owned(),
            Self::Null => "\"NULL\"".to_owned(),
            Self::Array(element) => format!("{}[]", element.scalar().duckdb_name()),
            Self::Map(key, value) => format!(
                "MAP({}, {})",
                key.scalar().duckdb_name(),
                value.scalar().duckdb_name()
            ),
            Self::Struct(fields) => {
                let fields: Vec<String> = fields
                    .iter()
                    .map(|field| {
                        format!(
                            "\"{}\" {}",
                            field.name.replace('"', "\"\""),
                            field.data_type.duckdb_name()
                        )
                    })
                    .collect();
                format!("STRUCT({})", fields.join(", "))
            }
            Self::StructArray(fields) => format!("{}[]", Self::Struct(fields).duckdb_name()),
            Self::NestedArray(element) => format!("{}[][]", element.scalar().duckdb_name()),
            Self::Variant => "JSON".to_owned(),
            Self::Geometry(_) | Self::Geography(_) => "GEOMETRY".to_owned(),
        }
    }

    /// Whether a value of the type is, or holds, a `TIMESTAMP`, whose text, parts and conversions depend on the session time zone; each type is named, so a new one must decide.
    pub fn zoned(self) -> bool {
        match self {
            Self::Timestamp => true,
            Self::Array(element) | Self::NestedArray(element) => element.scalar().zoned(),
            Self::Map(key, value) => key.scalar().zoned() || value.scalar().zoned(),
            Self::Struct(fields) | Self::StructArray(fields) => {
                fields.iter().any(|field| field.data_type.zoned())
            }
            Self::Boolean
            | Self::TinyInt
            | Self::SmallInt
            | Self::Int
            | Self::BigInt
            | Self::Float
            | Self::Double
            | Self::Decimal { .. }
            | Self::String
            | Self::LowerCaseString
            | Self::BinaryString
            | Self::Binary
            | Self::Date
            | Self::TimestampNtz
            | Self::Time
            | Self::CoarseTime(_)
            | Self::DayTimeInterval { .. }
            | Self::YearMonthInterval { .. }
            | Self::CalendarInterval
            | Self::Null
            | Self::Variant
            | Self::Geometry(_)
            | Self::Geography(_) => false,
        }
    }

    /// Whether the type is an exact integer.
    pub fn is_integral(self) -> bool {
        self.integer_digits().is_some()
    }

    /// The Databricks name of the type, as a result's metadata spells it.
    pub fn name(self) -> String {
        match self {
            Self::Boolean => "BOOLEAN".to_owned(),
            Self::TinyInt => "TINYINT".to_owned(),
            Self::SmallInt => "SMALLINT".to_owned(),
            Self::Int => "INT".to_owned(),
            Self::BigInt => "BIGINT".to_owned(),
            Self::Float => "FLOAT".to_owned(),
            Self::Double => "DOUBLE".to_owned(),
            Self::Decimal { precision, scale } => format!("DECIMAL({precision},{scale})"),
            Self::String => "STRING".to_owned(),
            Self::LowerCaseString => "STRING COLLATE UTF8_LCASE".to_owned(),
            Self::BinaryString => "STRING COLLATE UTF8_BINARY".to_owned(),
            Self::Binary => "BINARY".to_owned(),
            Self::Date => "DATE".to_owned(),
            Self::Timestamp => "TIMESTAMP".to_owned(),
            Self::TimestampNtz => "TIMESTAMP_NTZ".to_owned(),
            Self::Time => "TIME(6)".to_owned(),
            Self::CoarseTime(digits) => format!("TIME({digits})"),
            Self::DayTimeInterval { start, end } | Self::YearMonthInterval { start, end } => {
                format!("INTERVAL {}", IntervalField::qualifier(start, end))
            }
            Self::CalendarInterval => "INTERVAL".to_owned(),
            Self::Null => "VOID".to_owned(),
            Self::Array(element) => format!("ARRAY<{}>", element.scalar().name()),
            Self::Map(key, value) => {
                format!("MAP<{}, {}>", key.scalar().name(), value.scalar().name())
            }
            Self::Struct(fields) => {
                let fields: Vec<String> = fields
                    .iter()
                    .map(|field| format!("{}: {}", field.name, field.data_type.name()))
                    .collect();
                format!("STRUCT<{}>", fields.join(", "))
            }
            Self::StructArray(fields) => format!("ARRAY<{}>", Self::Struct(fields).name()),
            Self::NestedArray(element) => format!("ARRAY<ARRAY<{}>>", element.scalar().name()),
            Self::Variant => "VARIANT".to_owned(),
            Self::Geometry(Some(srid)) => format!("GEOMETRY({srid})"),
            Self::Geometry(None) => "GEOMETRY(ANY)".to_owned(),
            Self::Geography(Some(srid)) => format!("GEOGRAPHY({srid})"),
            Self::Geography(None) => "GEOGRAPHY(ANY)".to_owned(),
        }
    }

    /// The type as `TYPEOF` writes it, Spark's catalogString: lower-case names, `struct<name:type,...>`, `map<key,value>` and `array<element>` without spaces, a struct field's name as written; `None` for a field name that is no plain identifier or a string with an explicit collation, whose spellings no recording shows.
    pub fn catalog_name(self) -> Option<String> {
        match self {
            Self::Array(element) => Some(format!("array<{}>", element.scalar().catalog_name()?)),
            Self::Map(key, value) => Some(format!(
                "map<{},{}>",
                key.scalar().catalog_name()?,
                value.scalar().catalog_name()?
            )),
            Self::Struct(fields) => {
                let plain = |name: &str| {
                    name.chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                };
                let fields: Option<Vec<String>> = fields
                    .iter()
                    .map(|field| {
                        plain(field.name).then_some(())?;
                        Some(format!(
                            "{}:{}",
                            field.name,
                            field.data_type.catalog_name()?
                        ))
                    })
                    .collect();
                Some(format!("struct<{}>", fields?.join(",")))
            }
            Self::StructArray(fields) => {
                Some(format!("array<{}>", Self::Struct(fields).catalog_name()?))
            }
            Self::NestedArray(element) => Some(format!(
                "array<array<{}>>",
                element.scalar().catalog_name()?
            )),
            Self::LowerCaseString | Self::BinaryString => None,
            Self::Boolean
            | Self::TinyInt
            | Self::SmallInt
            | Self::Int
            | Self::BigInt
            | Self::Float
            | Self::Double
            | Self::Decimal { .. }
            | Self::String
            | Self::Binary
            | Self::Date
            | Self::Timestamp
            | Self::TimestampNtz
            | Self::Time
            | Self::CoarseTime(_)
            | Self::DayTimeInterval { .. }
            | Self::YearMonthInterval { .. }
            | Self::CalendarInterval
            | Self::Null
            | Self::Variant
            | Self::Geometry(_)
            | Self::Geography(_) => Some(self.name().to_ascii_lowercase()),
        }
    }

    /// The decimal digits an integer type's values may have, `None` for other types.
    pub fn integer_digits(self) -> Option<u8> {
        match self {
            Self::TinyInt => Some(3),
            Self::SmallInt => Some(5),
            Self::Int => Some(10),
            Self::BigInt => Some(19),
            _ => None,
        }
    }

    /// The interval `start TO end`, `None` unless `start` comes first and both are year-month or both day-time fields.
    pub fn ansi_interval(start: IntervalField, end: IntervalField) -> Option<Self> {
        let year_month = |field: IntervalField| field <= IntervalField::Month;
        match (year_month(start), year_month(end)) {
            _ if start > end => None,
            (true, true) => Some(Self::YearMonthInterval { start, end }),
            (false, false) => Some(Self::DayTimeInterval { start, end }),
            _ => None,
        }
    }

    /// Whether the type is a day-time or a year-month interval, which has an order.
    pub fn is_ansi_interval(self) -> bool {
        matches!(
            self,
            Self::DayTimeInterval { .. } | Self::YearMonthInterval { .. }
        )
    }

    /// Whether the type is one of Databricks's intervals, whose result columns are written as its text.
    pub fn is_interval(self) -> bool {
        matches!(
            self,
            Self::DayTimeInterval { .. } | Self::YearMonthInterval { .. } | Self::CalendarInterval
        )
    }

    /// Whether the type is an array, a map, a struct or a VARIANT, which no rule compares or orders here.
    pub fn is_nested(self) -> bool {
        matches!(
            self,
            Self::Array(_)
                | Self::Map(..)
                | Self::Struct(_)
                | Self::StructArray(_)
                | Self::NestedArray(_)
                | Self::Variant
        )
    }

    /// `ARRAY<STRUCT<...>>` of `fields`, `None` when a field is itself nested other than as an array of scalars.
    pub fn struct_array(fields: &'static [StructField]) -> Option<Self> {
        (!fields
            .iter()
            .any(|field| field.data_type.is_nested() && !matches!(field.data_type, Self::Array(_))))
        .then_some(Self::StructArray(fields))
    }

    /// `ARRAY<ARRAY<T>>` of `element`, `None` for elements whose text no rule writes inside a nested array: floats, decimals, dates and times.
    pub fn nested_array(element: Element) -> Option<Self> {
        matches!(
            element,
            Element::Boolean
                | Element::TinyInt
                | Element::SmallInt
                | Element::Int
                | Element::BigInt
                | Element::String
                | Element::Null
        )
        .then_some(Self::NestedArray(element))
    }

    /// Whether the type is a GEOMETRY or a GEOGRAPHY, which no rule compares, orders or groups.
    pub fn is_shape(self) -> bool {
        matches!(self, Self::Geometry(_) | Self::Geography(_))
    }

    /// Whether the type is a number: an integer, a float or a decimal.
    pub fn is_numeric(self) -> bool {
        self.is_integral() || matches!(self, Self::Float | Self::Double | Self::Decimal { .. })
    }
}

/// DuckDB SQL for one Databricks statement, and what the conversion relied on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Converted {
    /// The DuckDB SQL.
    pub sql: String,
    /// Each result column's name and Databricks type.
    pub columns: Vec<(String, DatabricksType)>,
    /// The rules applied.
    pub provenance: Provenance,
}

/// One converted expression: its DuckDB SQL and its Databricks type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Emitted {
    /// The DuckDB SQL, parenthesised wherever precedence could change its reading.
    pub(crate) sql: String,
    /// The Databricks type.
    pub(crate) data_type: DatabricksType,
    /// The literal the expression is, when it is one.
    pub(crate) literal: Option<Literal>,
    /// For a GEOMETRY(ANY) read by TO_GEOMETRY: the DuckDB SQL of each value's SRID, which DuckDB's GEOMETRY does not keep; `None` wherever it is not known.
    pub(crate) srid: Option<String>,
}

/// Where a query's result columns go, which decides the column types a rule must write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Output {
    /// The statement's result, written as Databricks returns it.
    Written,
    /// A derived table or common table the query around it reads, kept as DuckDB values.
    Read,
    /// Any other nested query, kept as DuckDB values: a subquery in an expression, a set operation's branches below the result, a PIVOT's grouping, or rows a statement stores.
    Kept,
}

/// A literal as written: a number, with its sign, or a string's value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Literal {
    /// A number such as `-7`, `2.50` or `1e3`.
    Number(String),
    /// A string's value.
    Text(String),
}

/// What a function's arguments may be and what it returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signature {
    /// One number in, the same type out.
    SameNumber,
    /// Two or more values of one type in, that type out.
    SameType,
    /// Exactly two values of one type in, that type out.
    TwoOfOneType,
    /// One string in, spaces trimmed: Databricks trims only U+0020, so DuckDB is told the same.
    TrimSpaces,
}

/// The value a setting that changes nothing on DuckDB takes, which Databricks checks before it accepts the SET.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InertValue {
    /// A whole number of bytes, optionally followed by a unit such as `m` or `gb`.
    ByteSize,
    /// `true` or `false`.
    Boolean,
    /// A string, set under a string key with `QUERY_TAGS['key']`.
    Tag,
    /// A whole number of seconds up to `STATEMENT_TIMEOUT_MAX`.
    Seconds,
}

/// The search path a Databricks session resolves an unqualified function name on, as `SET PATH` sets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchPath {
    /// `DEFAULT_PATH`, the path a session starts with: the built-in functions, then the current schema's.
    Default,
    /// `SYSTEM_PATH`: the built-in functions alone, so a function of the current schema resolves only by a qualified name.
    System,
    /// `SYSTEM_PATH, CURRENT_SCHEMA`: the built-in functions, then the current schema's.
    SystemThenSchema,
}

/// Which way a shift moves bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shift {
    /// `<<` and SHIFTLEFT.
    Left,
    /// `>>` and SHIFTRIGHT, keeping the sign.
    Right,
    /// `>>>` and SHIFTRIGHTUNSIGNED, filling with zeros.
    RightUnsigned,
}

/// A run of the format digits `0` and `9` before a number format's point, and whether its leading `0` writes each digit the value lacks as a zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DigitRun {
    /// How many digits the run holds.
    pub(crate) digits: usize,
    /// Whether the run starts with `0`, so a value must fill it exactly when read and is zero-padded when written.
    pub(crate) exact: bool,
}

/// A TO_CHAR or TO_NUMBER format without sign tokens: an optional `$`, digit runs split by `,` or `G`, then an optional point and fraction digits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NumberFormat {
    /// Whether `$` starts the format.
    pub(crate) leading_dollar: bool,
    /// The digit runs before the point, split by `,` or `G`, left to right.
    pub(crate) whole: Vec<DigitRun>,
    /// Whether the format has a point, `.` or `D`.
    pub(crate) point: bool,
    /// How many digits follow the point.
    pub(crate) fraction: usize,
}

/// One read of an effect case's state, as the case names it: a table's rows, the case's tables, or the time zone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffectProbe {
    /// The catalogue facts read, `tables` or `session`; absent to read the rows of `table`.
    pub catalogue: Option<String>,
    /// The table or view read.
    pub table: Option<String>,
    /// The settings read.
    pub names: Vec<String>,
}

/// An effect case converted: its setup, its statements and its probes as DuckDB SQL, and the rules used.
#[derive(Clone, Debug)]
pub struct ConvertedEffect {
    /// The setup, one DuckDB statement or `;`-joined run per source statement.
    pub setup: Vec<String>,
    /// The statements under test, one per source statement.
    pub statements: Vec<String>,
    /// The probes, one per source probe.
    pub probes: Vec<String>,
    /// The rules used.
    pub provenance: Provenance,
}
