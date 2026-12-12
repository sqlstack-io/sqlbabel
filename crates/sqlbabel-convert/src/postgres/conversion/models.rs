//! PostgreSQL conversion results and the types conversion tracks.

use crate::postgres::conversion::constants::{
    ENUM_VALUE, GEO_BOX, GEO_CIRCLE, GEO_PATH, GEO_POINT, GEO_POINTS, TS_QUERY, TS_VECTOR,
};
use serde::Serialize;
use sqlbabel_diagnostics::provenance::models::Provenance;

/// A PostgreSQL type a converted value is known to have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PostgresType {
    /// `boolean`.
    Boolean,
    /// `smallint`, a signed 16-bit integer.
    SmallInt,
    /// `integer`, a signed 32-bit integer.
    Integer,
    /// `bigint`, a signed 64-bit integer.
    BigInt,
    /// `numeric`, held here only where its values fit a 38-digit decimal.
    Numeric {
        /// The digits every value fits, 1 to 38.
        precision: u8,
        /// The digits after the point every value fits.
        scale: u8,
        /// Whether the type is `numeric(p, s)`, which pads each value to its scale; plain `numeric` keeps each value's own.
        declared: bool,
        /// Whether every value is known to be held at `scale`, as a literal, a `numeric(p, s)` and an input column whose values share one scale are; PostgreSQL's scale rules read each value's own.
        uniform: bool,
    },
    /// `real`, a 4-byte float.
    Real,
    /// `double precision`, an 8-byte float.
    Double,
    /// `text`, compared bytewise in the C collation.
    Text,
    /// `varchar` without a length, the result of a cast to it; no rule takes it where `text` goes.
    Varchar,
    /// `date`, which may be infinite.
    Date,
    /// `timestamp without time zone`, which may be infinite.
    Timestamp,
    /// `timestamp with time zone`, an instant DuckDB's TIMESTAMPTZ holds and both show in the session's zone.
    Timestamptz,
    /// `time without time zone`, which may be the end of the day.
    Time,
    /// `time with time zone`: a time of day, which may be the end of the day, and its own UTC offset, as DuckDB's TIMETZ holds both.
    Timetz,
    /// `record` that `json_to_record` or `jsonb_to_record` gives without a column definition list: only ever NULL here, written as PostgreSQL's text.
    Record,
    /// `interval`: months, days and microseconds, as DuckDB's INTERVAL holds them; never infinite here.
    Interval,
    /// `uuid`.
    Uuid,
    /// `bit(n)` or `bit varying`, whose values each keep their own length, never zero bits here.
    Bit {
        /// Whether the type is `bit varying`.
        varying: bool,
        /// The length the type declares, as a column's or a cast's `bit(n)` does; none for an operator's result.
        length: Option<u32>,
    },
    /// `regtype`, the result of `pg_typeof`.
    RegType,
    /// `bytea`, a byte string, as DuckDB's BLOB.
    Bytea,
    /// `name`, an identifier's text of at most 63 bytes.
    Name,
    /// `character(n)`, text padded with spaces to its length, which most rules do not take as text.
    Bpchar {
        /// The length every value is padded to.
        length: u32,
        /// Whether the type carries that length, as `character(n)` does; a character constant such as `N'ab'` is `bpchar` with none, though its value keeps the length it is written with.
        declared: bool,
    },
    /// `integer[]`, one-dimensional with lower bound 1, as a DuckDB `INTEGER[]`.
    IntegerArray,
    /// `text[]`, one-dimensional with lower bound 1, as a DuckDB `VARCHAR[]`.
    TextArray,
    /// `name[]`, what `current_schemas` returns, as a DuckDB `VARCHAR[]`; no rule takes it where `text[]` goes.
    NameArray,
    /// `integer[]` of any dimensions, such as `array_fill` and a nested `ARRAY[]` make, held as PostgreSQL's text of it; no rule reads into it.
    IntegerArrayText,
    /// `text[]` of any dimensions, held as PostgreSQL's text of it like `IntegerArrayText`.
    TextArrayText,
    /// `json` DuckDB's JSON holds as written: no space between tokens, no duplicate keys, integers of up to 18 digits, and strings escaped as DuckDB escapes them, without the controls whose escapes it spells in capitals.
    Json,
    /// `json` read or built at run time, shown as written; no rule reads into it.
    JsonText,
    /// `jsonpath` of the accessors `$`, `.key`, `[*]`, `[n]` and `.*` in lax mode, as a DuckDB `VARCHAR[]` of its steps.
    JsonPath,
    /// `jsonb` as DuckDB's JSON of its parts: keys in PostgreSQL's order without duplicates, integers of up to 18 digits, strings as for `json`, and no space between tokens, which PostgreSQL's text adds.
    Jsonb,
    /// `void`, what `pg_sleep` and `setseed` return: PostgreSQL writes it as empty text and has no comparison for it.
    Void,
    /// A value of an enum type the script created, `id` its place among them: held as a struct of its label's position, by which DuckDB orders it as PostgreSQL does, and the label.
    Enum {
        /// The type's place among the enum types the script created.
        id: u8,
    },
    /// A geometric value, held as DuckDB structs and lists of DOUBLE coordinates and written as PostgreSQL's text of it.
    Geometric(Shape),
    /// `money`: whole cents in a BIGINT, written as lc_monetary C writes it, such as `-$1,234.50`.
    Money,
    /// `"char"`: one byte, or none, as a VARCHAR; a byte past ASCII is written as its octal escape.
    Char,
    /// `inet`, `cidr`, `macaddr` or `macaddr8`, held as `Net::duckdb_name` describes.
    Network(Net),
    /// A range of `Subtype`, held as `Subtype::range_duckdb` describes.
    Range(Subtype),
    /// A multirange of `Subtype`: a list of its ranges, sorted, none empty and no two touching.
    Multirange(Subtype),
    /// `pg_lsn`, a WAL location, as a UBIGINT.
    Lsn,
    /// `xid8`, a full transaction ID, as a UBIGINT.
    Xid8,
    /// `oid`, an object identifier, as a UINTEGER.
    Oid,
    /// `pg_snapshot`, or `txid_snapshot` where `txid`, as `STRUCT(xmin UBIGINT, xmax UBIGINT, xip UBIGINT[])`.
    Snapshot {
        /// Whether the type is `txid_snapshot`, whose functions give its IDs as `bigint`.
        txid: bool,
    },
    /// `tsvector`: its lexemes, sorted, each with its positions as `weight << 14 | position`, as `TS_VECTOR` describes.
    TsVector,
    /// `tsquery`: PostgreSQL's text of it, its top operator's priority and its nodes in postfix order, as `TS_QUERY` describes.
    TsQuery,
    /// `xml`, as the VARCHAR of the text PostgreSQL keeps for it.
    Xml,
    /// The type of a bare `NULL`, which PostgreSQL resolves from its context.
    Null,
}

/// A tsquery node in postfix order: a lexeme, or an operator over the nodes before it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum QueryNode {
    /// A lexeme, the weights it is limited to as a mask (A 8, B 4, C 2, D 1), and whether it matches as a prefix.
    Operand {
        /// The lexeme.
        word: String,
        /// The weights it matches, none for all.
        weights: u8,
        /// Whether it matches every lexeme it starts.
        prefix: bool,
    },
    /// `!`.
    Not,
    /// `&`.
    And,
    /// `|`.
    Or,
    /// `<distance>`.
    Phrase(u16),
}

/// PostgreSQL's geometric types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// `point`: `{'x': x, 'y': y}`.
    Point,
    /// `lseg`: a list of its two end points.
    Lseg,
    /// `line`: `{'a': a, 'b': b, 'c': c}` of `ax + by + c = 0`.
    Line,
    /// `box`: `{'high': point, 'low': point}`, the upper right corner first.
    Box,
    /// `path`: `{'closed': closed, 'points': points}`.
    Path,
    /// `polygon`: a list of its points.
    Polygon,
    /// `circle`: `{'center': point, 'radius': radius}`.
    Circle,
}

impl Shape {
    /// Every shape, in the order PostgreSQL's documentation lists them.
    pub const ALL: [Shape; 7] = [
        Shape::Point,
        Shape::Lseg,
        Shape::Line,
        Shape::Box,
        Shape::Path,
        Shape::Polygon,
        Shape::Circle,
    ];

    /// The type's name in SQL, as `pg_type` spells it.
    pub fn sql_name(self) -> &'static str {
        match self {
            Shape::Point => "point",
            Shape::Lseg => "lseg",
            Shape::Line => "line",
            Shape::Box => "box",
            Shape::Path => "path",
            Shape::Polygon => "polygon",
            Shape::Circle => "circle",
        }
    }

    /// The DuckDB type holding the shape's values.
    pub fn duckdb_name(self) -> &'static str {
        match self {
            Shape::Point => GEO_POINT,
            Shape::Lseg | Shape::Polygon => GEO_POINTS,
            Shape::Line => "STRUCT(a DOUBLE, b DOUBLE, c DOUBLE)",
            Shape::Box => GEO_BOX,
            Shape::Path => GEO_PATH,
            Shape::Circle => GEO_CIRCLE,
        }
    }
}

/// PostgreSQL's network address types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Net {
    /// `inet`: an address and its mask length, any bits right of the mask kept.
    Inet,
    /// `cidr`: a network, no bit set right of its mask.
    Cidr,
    /// `macaddr`: 6 bytes.
    Macaddr,
    /// `macaddr8`: 8 bytes.
    Macaddr8,
}

impl Net {
    /// The type's name in SQL, as `pg_type` spells it.
    pub fn sql_name(self) -> &'static str {
        match self {
            Net::Inet => "inet",
            Net::Cidr => "cidr",
            Net::Macaddr => "macaddr",
            Net::Macaddr8 => "macaddr8",
        }
    }

    /// The DuckDB type holding the values: an address's family, 4 or 6, mask length and bits, or a MAC address's bytes.
    pub fn duckdb_name(self) -> &'static str {
        match self {
            Net::Inet | Net::Cidr => "STRUCT(family INTEGER, bits INTEGER, address UHUGEINT)",
            Net::Macaddr | Net::Macaddr8 => "UBIGINT",
        }
    }
}

/// The subtypes of PostgreSQL's built-in ranges that conversion holds, and of the range types a script created over `float8` or `integer`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Subtype {
    /// `int4range`, discrete.
    Int4,
    /// `int8range`, discrete.
    Int8,
    /// `numrange`, continuous; each bound keeps the scale its value is written with.
    Num,
    /// `daterange`, discrete.
    Date,
    /// `tsrange`, continuous.
    Ts,
    /// `tstzrange`, continuous; its bounds are instants, written in the session's time zone.
    Tstz,
    /// A range type the script created over `float8`, continuous; `id` is its place among the range types the script created.
    Float {
        /// The type's place among the range types the script created.
        id: u8,
    },
    /// A range type the script created over `integer` without a canonical function, so continuous: it keeps each bound inclusive or exclusive as written.
    Integer {
        /// The type's place among the range types the script created.
        id: u8,
    },
}

impl Subtype {
    /// Every subtype held.
    pub const ALL: [Subtype; 6] = [
        Subtype::Int4,
        Subtype::Int8,
        Subtype::Num,
        Subtype::Date,
        Subtype::Ts,
        Subtype::Tstz,
    ];

    /// The range type's name, as `pg_type` spells it.
    pub fn range_name(self) -> &'static str {
        match self {
            Subtype::Int4 => "int4range",
            Subtype::Int8 => "int8range",
            Subtype::Num => "numrange",
            Subtype::Date => "daterange",
            Subtype::Ts => "tsrange",
            Subtype::Tstz => "tstzrange",
            Subtype::Float { .. } | Subtype::Integer { .. } => "range",
        }
    }

    /// The multirange type's name, as `pg_type` spells it.
    pub fn multirange_name(self) -> &'static str {
        match self {
            Subtype::Int4 => "int4multirange",
            Subtype::Int8 => "int8multirange",
            Subtype::Num => "nummultirange",
            Subtype::Date => "datemultirange",
            Subtype::Ts => "tsmultirange",
            Subtype::Tstz => "tstzmultirange",
            Subtype::Float { .. } | Subtype::Integer { .. } => "multirange",
        }
    }

    /// The DuckDB type of a bound's value.
    pub fn value_duckdb(self) -> &'static str {
        match self {
            Subtype::Int4 => "INTEGER",
            Subtype::Int8 => "BIGINT",
            Subtype::Num => "DECIMAL(38, 18)",
            Subtype::Date => "DATE",
            Subtype::Ts => "TIMESTAMP",
            Subtype::Tstz => "TIMESTAMPTZ",
            Subtype::Float { .. } => "DOUBLE",
            Subtype::Integer { .. } => "INTEGER",
        }
    }

    /// The type of a bound's value, which polymorphic functions resolve `anyelement` to; `None` for `numeric`, whose values each keep a scale.
    pub fn element(self) -> Option<PostgresType> {
        match self {
            Subtype::Int4 => Some(PostgresType::Integer),
            Subtype::Int8 => Some(PostgresType::BigInt),
            Subtype::Date => Some(PostgresType::Date),
            Subtype::Ts => Some(PostgresType::Timestamp),
            Subtype::Tstz => Some(PostgresType::Timestamptz),
            Subtype::Float { .. } => Some(PostgresType::Double),
            Subtype::Integer { .. } => Some(PostgresType::Integer),
            Subtype::Num => None,
        }
    }

    /// Whether a script created the range type, which has a name of its own.
    pub fn created(self) -> bool {
        matches!(self, Subtype::Float { .. } | Subtype::Integer { .. })
    }

    /// Whether PostgreSQL holds the range in its canonical `[)` form.
    pub fn discrete(self) -> bool {
        matches!(self, Subtype::Int4 | Subtype::Int8 | Subtype::Date)
    }

    /// The DuckDB type of a range: its lower and upper bound, each a struct DuckDB orders as range_cmp_bounds does, and for numrange the scale of each bound's value.
    pub fn range_duckdb(self) -> String {
        let bound = format!(
            "STRUCT(inf INTEGER, value {}, step INTEGER)",
            self.value_duckdb()
        );
        let scales = match self {
            Subtype::Num => ", lo_scale INTEGER, hi_scale INTEGER",
            _ => "",
        };
        format!("STRUCT(lo {bound}, hi {bound}{scales})")
    }
}

impl PostgresType {
    /// The DuckDB type holding the same values.
    pub fn duckdb_name(self) -> String {
        match self {
            Self::Boolean => "BOOLEAN".to_owned(),
            Self::SmallInt => "SMALLINT".to_owned(),
            Self::Integer => "INTEGER".to_owned(),
            Self::BigInt => "BIGINT".to_owned(),
            Self::Numeric {
                precision, scale, ..
            } => format!("DECIMAL({precision}, {scale})"),
            Self::Real => "FLOAT".to_owned(),
            Self::Double => "DOUBLE".to_owned(),
            Self::Text | Self::Varchar | Self::RegType => "VARCHAR".to_owned(),
            Self::Date => "DATE".to_owned(),
            Self::Timestamp => "TIMESTAMP".to_owned(),
            Self::Timestamptz => "TIMESTAMPTZ".to_owned(),
            Self::Time => "TIME".to_owned(),
            Self::Timetz => "TIMETZ".to_owned(),
            Self::Record => "VARCHAR".to_owned(),
            Self::Interval => "INTERVAL".to_owned(),
            Self::Uuid => "UUID".to_owned(),
            Self::Bit { .. } => "BIT".to_owned(),
            Self::Bytea => "BLOB".to_owned(),
            Self::Name | Self::Bpchar { .. } => "VARCHAR".to_owned(),
            Self::IntegerArray => "INTEGER[]".to_owned(),
            Self::JsonPath => "VARCHAR[]".to_owned(),
            Self::TextArray | Self::NameArray => "VARCHAR[]".to_owned(),
            Self::Json | Self::Jsonb => "JSON".to_owned(),
            Self::JsonText | Self::Void | Self::IntegerArrayText | Self::TextArrayText => {
                "VARCHAR".to_owned()
            }
            Self::Enum { .. } => ENUM_VALUE.to_owned(),
            Self::Geometric(shape) => shape.duckdb_name().to_owned(),
            Self::Money => "BIGINT".to_owned(),
            Self::Char => "VARCHAR".to_owned(),
            Self::Network(net) => net.duckdb_name().to_owned(),
            Self::Range(sub) => sub.range_duckdb(),
            Self::Multirange(sub) => format!("{}[]", sub.range_duckdb()),
            Self::Lsn | Self::Xid8 => "UBIGINT".to_owned(),
            Self::Oid => "UINTEGER".to_owned(),
            Self::TsVector => TS_VECTOR.to_owned(),
            Self::TsQuery => TS_QUERY.to_owned(),
            Self::Xml => "VARCHAR".to_owned(),
            Self::Snapshot { .. } => "STRUCT(xmin UBIGINT, xmax UBIGINT, xip UBIGINT[])".to_owned(),
            Self::Null => "\"NULL\"".to_owned(),
        }
    }

    /// The PostgreSQL name of the type, as a recording's metadata spells it.
    pub fn name(self) -> String {
        match self {
            Self::Boolean => "BOOL".to_owned(),
            Self::SmallInt => "INT2".to_owned(),
            Self::Integer => "INT4".to_owned(),
            Self::BigInt => "INT8".to_owned(),
            Self::Numeric {
                precision,
                scale,
                declared: true,
                ..
            } => format!("NUMERIC({precision},{scale})"),
            Self::Numeric { .. } => "NUMERIC".to_owned(),
            Self::Real => "FLOAT4".to_owned(),
            Self::Double => "FLOAT8".to_owned(),
            Self::Text => "TEXT".to_owned(),
            Self::Varchar => "VARCHAR".to_owned(),
            Self::RegType => "REGTYPE".to_owned(),
            Self::Bytea => "BYTEA".to_owned(),
            Self::Name => "NAME".to_owned(),
            Self::Bpchar {
                length,
                declared: true,
            } => format!("BPCHAR({length})"),
            Self::Bpchar { .. } => "BPCHAR".to_owned(),
            Self::IntegerArray | Self::IntegerArrayText => "_INT4".to_owned(),
            Self::TextArray | Self::TextArrayText => "_TEXT".to_owned(),
            Self::NameArray => "_NAME".to_owned(),
            Self::Json | Self::JsonText => "JSON".to_owned(),
            Self::Jsonb => "JSONB".to_owned(),
            Self::JsonPath => "JSONPATH".to_owned(),
            Self::Date => "DATE".to_owned(),
            Self::Timestamp => "TIMESTAMP".to_owned(),
            Self::Timestamptz => "TIMESTAMPTZ".to_owned(),
            Self::Time => "TIME".to_owned(),
            Self::Timetz => "TIMETZ".to_owned(),
            Self::Record => "RECORD".to_owned(),
            Self::Interval => "INTERVAL".to_owned(),
            Self::Uuid => "UUID".to_owned(),
            Self::Bit { varying, length } => {
                let name = match varying {
                    true => "VARBIT",
                    false => "BIT",
                };
                match length {
                    Some(length) => format!("{name}({length})"),
                    None => name.to_owned(),
                }
            }
            Self::Void => "VOID".to_owned(),
            Self::Enum { .. } => "ENUM".to_owned(),
            Self::Geometric(shape) => shape.sql_name().to_ascii_uppercase(),
            Self::Money => "MONEY".to_owned(),
            Self::Char => "CHAR".to_owned(),
            Self::Network(net) => net.sql_name().to_ascii_uppercase(),
            Self::Range(sub) => sub.range_name().to_ascii_uppercase(),
            Self::Multirange(sub) => sub.multirange_name().to_ascii_uppercase(),
            Self::Lsn => "PG_LSN".to_owned(),
            Self::TsVector => "TSVECTOR".to_owned(),
            Self::TsQuery => "TSQUERY".to_owned(),
            Self::Xml => "XML".to_owned(),
            Self::Xid8 => "XID8".to_owned(),
            Self::Oid => "OID".to_owned(),
            Self::Snapshot { txid: false } => "PG_SNAPSHOT".to_owned(),
            Self::Snapshot { txid: true } => "TXID_SNAPSHOT".to_owned(),
            Self::Null => "UNKNOWN".to_owned(),
        }
    }

    /// The type's name as PostgreSQL's `regtype` output writes it, `None` for text, which may be a `varchar`.
    pub fn regtype(self) -> Option<&'static str> {
        Some(match self {
            Self::Boolean => "boolean",
            Self::SmallInt => "smallint",
            Self::Integer => "integer",
            Self::BigInt => "bigint",
            Self::Numeric { .. } => "numeric",
            Self::Real => "real",
            Self::Double => "double precision",
            Self::Date => "date",
            Self::Timestamp => "timestamp without time zone",
            Self::Timestamptz => "timestamp with time zone",
            Self::Time => "time without time zone",
            Self::Timetz => "time with time zone",
            Self::Record => "record",
            Self::Interval => "interval",
            Self::Uuid => "uuid",
            Self::Bit { varying: false, .. } => "bit",
            Self::Bit { varying: true, .. } => "bit varying",
            Self::Varchar => "character varying",
            Self::RegType => "regtype",
            Self::Bytea => "bytea",
            Self::Name => "name",
            Self::Bpchar { .. } => "character",
            Self::IntegerArray | Self::IntegerArrayText => "integer[]",
            Self::TextArray | Self::TextArrayText => "text[]",
            Self::NameArray => "name[]",
            Self::Json | Self::JsonText => "json",
            Self::Jsonb => "jsonb",
            Self::JsonPath => "jsonpath",
            Self::Void => "void",
            Self::Geometric(shape) => shape.sql_name(),
            Self::Money => "money",
            Self::Char => "\"char\"",
            Self::Network(net) => net.sql_name(),
            Self::Range(sub) | Self::Multirange(sub) if sub.created() => return None,
            Self::Range(sub) => sub.range_name(),
            Self::Multirange(sub) => sub.multirange_name(),
            Self::Lsn => "pg_lsn",
            Self::TsVector => "tsvector",
            Self::TsQuery => "tsquery",
            Self::Xml => "xml",
            Self::Xid8 => "xid8",
            Self::Oid => "oid",
            Self::Snapshot { txid: false } => "pg_snapshot",
            Self::Snapshot { txid: true } => "txid_snapshot",
            Self::Null => "unknown",
            Self::Text | Self::Enum { .. } => return None,
        })
    }

    /// The decimal digits an integer type's values may have, `None` for other types.
    pub fn integer_digits(self) -> Option<u8> {
        match self {
            Self::SmallInt => Some(5),
            Self::Integer => Some(10),
            Self::BigInt => Some(19),
            _ => None,
        }
    }

    /// Whether the type is an exact integer.
    pub fn is_integral(self) -> bool {
        self.integer_digits().is_some()
    }

    /// Whether the type is `numeric`.
    pub fn is_numeric(self) -> bool {
        matches!(self, Self::Numeric { .. })
    }

    /// The type a function passing its argument's type through returns: PostgreSQL drops a `character(n)` length there.
    pub fn passed_through(self) -> Self {
        match self {
            Self::Bpchar { length, .. } => Self::Bpchar {
                length,
                declared: false,
            },
            other => other,
        }
    }

    /// The scale every value is held at: 0 for an integer, a `numeric`'s scale where each value is known to be at it; `None` where values keep scales of their own.
    pub fn value_scale(self) -> Option<u8> {
        match self {
            Self::Numeric {
                scale,
                declared,
                uniform,
                ..
            } => (declared || uniform).then_some(scale),
            other => other.integer_digits().map(|_| 0),
        }
    }

    /// Whether the type is an exact number: an integer or a `numeric`.
    pub fn is_exact(self) -> bool {
        self.is_integral() || self.is_numeric()
    }

    /// Whether the type is text a string function takes as `text`: `text`, `varchar` or `name`.
    pub fn is_text(self) -> bool {
        matches!(self, Self::Text | Self::Varchar | Self::Name)
    }

    /// Whether the type is a date or a timestamp, which may be infinite.
    pub fn is_dated(self) -> bool {
        matches!(self, Self::Date | Self::Timestamp | Self::Timestamptz)
    }

    /// Whether the type holds an instant or an offset the session time zone writes or reads: `timestamptz`, `timetz` or a range of `timestamptz`.
    pub fn is_zoned(self) -> bool {
        matches!(
            self,
            Self::Timestamptz
                | Self::Timetz
                | Self::Range(Subtype::Tstz)
                | Self::Multirange(Subtype::Tstz)
        )
    }

    /// Whether the type is a float.
    pub fn is_float(self) -> bool {
        matches!(self, Self::Real | Self::Double)
    }

    /// Whether the type is `json` or `jsonb` held in DuckDB's JSON, which the JSON operators and functions read.
    pub fn is_json(self) -> bool {
        matches!(self, Self::Json | Self::Jsonb)
    }

    /// The element type of an array type, `None` for other types.
    pub fn element(self) -> Option<Self> {
        match self {
            Self::IntegerArray => Some(Self::Integer),
            Self::TextArray => Some(Self::Text),
            Self::Multirange(sub) => Some(Self::Range(sub)),
            _ => None,
        }
    }

    /// The array type of an element type, `None` where no rule holds such arrays.
    pub fn array(self) -> Option<Self> {
        match self {
            Self::Integer => Some(Self::IntegerArray),
            Self::Text => Some(Self::TextArray),
            _ => None,
        }
    }
}

/// DuckDB SQL for one PostgreSQL statement, and what the conversion relied on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Converted {
    /// The DuckDB SQL.
    pub sql: String,
    /// Each result column's name and PostgreSQL type.
    pub columns: Vec<(String, PostgresType)>,
    /// The rules applied.
    pub provenance: Provenance,
}

/// One converted expression: its DuckDB SQL and its PostgreSQL type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Emitted {
    /// The DuckDB SQL, parenthesised wherever precedence could change its reading.
    pub(crate) sql: String,
    /// The PostgreSQL type.
    pub(crate) data_type: PostgresType,
    /// The literal the expression is, when it is one.
    pub(crate) literal: Option<Literal>,
}

/// A literal as written: a number, with its sign, or a string's value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Literal {
    /// A number in plain decimal digits, such as `-7` or `2.50`.
    Number(String),
    /// A string's value, whose type PostgreSQL leaves unknown until its context resolves it.
    Text(String),
    /// A bit string's digits, never empty.
    Bits(String),
    /// A float constant folded at convert time, by its bits, so guards can leave out what it cannot do.
    Float(u64),
    /// An array of text constants folded at convert time, such as the search path's schemas, so its text is written once.
    Labels(Vec<String>),
    /// A string typed `character` with no length, as `N'...'` writes it: PostgreSQL's unrestricted `bpchar`, which neither pads nor truncates another value it meets.
    Unpadded(String),
    /// A geometric constant folded at convert time: its coordinates' bits, in the order `shape_constant` takes them.
    Shape(Vec<u64>),
    /// A money constant folded at convert time, in cents.
    Money(i64),
    /// A range or multirange constant read at convert time, with the text PostgreSQL writes for it, `None` where the session's time zone writes it.
    Range(Option<String>),
    /// An `inet` or `cidr` constant folded at convert time.
    Address(Address),
    /// A `macaddr` or `macaddr8` constant folded at convert time, its bytes in the low bits.
    Mac(u64),
    /// A tsvector constant: its lexemes, sorted, each with its positions as `weight << 14 | position`.
    Lexemes(Vec<(String, Vec<u16>)>),
    /// A tsquery constant: its nodes in postfix order.
    Query(Vec<QueryNode>),
    /// An xml constant read at convert time: its text, which PostgreSQL keeps as written.
    Xml(String),
}

/// An `inet` or `cidr` value as network.c holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Address {
    /// Whether the address is IPv6.
    pub(crate) v6: bool,
    /// The mask length, 0 to 32 for IPv4 and 0 to 128 for IPv6.
    pub(crate) bits: u32,
    /// The address, an IPv4 one in the low 32 bits.
    pub(crate) value: u128,
}

/// A field PostgreSQL's `extract`, `date_part` and `date_trunc` name, as its unit tables decode it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateUnit {
    /// Microseconds, with the seconds.
    Microseconds,
    /// Milliseconds, with the seconds.
    Milliseconds,
    /// Seconds with their fraction.
    Second,
    /// Minutes.
    Minute,
    /// Hours.
    Hour,
    /// The day of the month, or an interval's days.
    Day,
    /// The ISO week.
    Week,
    /// The month.
    Month,
    /// The quarter.
    Quarter,
    /// The year, before Christ negative.
    Year,
    /// The decade.
    Decade,
    /// The century.
    Century,
    /// The millennium.
    Millennium,
    /// The ISO 8601 week-numbering year.
    Isoyear,
    /// The day of the week, Sunday 0.
    Dow,
    /// The ISO day of the week, Sunday 7.
    Isodow,
    /// The day of the year.
    Doy,
    /// Seconds since 1970, or an interval's length in seconds.
    Epoch,
}

/// An interval unit PostgreSQL's input reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IntervalUnit {
    /// Its spellings.
    pub names: &'static [&'static str],
    /// The months one of it is.
    pub months: i64,
    /// The days one of it is.
    pub days: i64,
    /// The microseconds one of it is.
    pub micros: i64,
}

/// How an interval is scaled by a float: times a factor or over a divisor, written as DuckDB's operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scaling {
    /// `interval * factor` or `factor * interval`.
    Times,
    /// `interval / divisor`.
    Over,
}

impl std::fmt::Display for Scaling {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Scaling::Times => "*",
            Scaling::Over => "/",
        })
    }
}

/// One read of an effect case's state, as the case names it: a table's rows, or a kind of catalogue facts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffectProbe {
    /// The catalogue facts read, such as `sequences`; absent to read the rows of `table`.
    pub catalogue: Option<String>,
    /// The table read.
    pub table: Option<String>,
    /// The sequences, indexes or settings read.
    pub names: Vec<String>,
}

/// An effect case converted: its setup, its statements and its probes as DuckDB SQL, and the rules used.
#[derive(Clone, Debug)]
pub struct ConvertedEffect {
    /// The setup, with the sequences serial columns draw from created before their tables.
    pub setup: Vec<String>,
    /// The statements under test, one per source statement.
    pub statements: Vec<String>,
    /// The probes, one per source probe.
    pub probes: Vec<String>,
    /// The rules used.
    pub provenance: Provenance,
}
