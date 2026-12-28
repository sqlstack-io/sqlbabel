//! ClickHouse conversion results and the types conversion tracks.

use serde::Serialize;
use sqlbabel_blocks::steps::models::StepSite;
use sqlbabel_diagnostics::provenance::models::Provenance;

use crate::clickhouse::conversion::constants::MAX_INTEGER_BITS;

/// A ClickHouse type a converted value is known to have, `Nullable` aside, which [`Emitted`] tracks apart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClickHouseType {
    /// A map's resolved ClickHouse and DuckDB type names, including value nullability.
    Map(Box<(String, String)>),
    /// An unnamed tuple, with each field's type and nullability in source order.
    Tuple(Box<[(ClickHouseType, bool)]>),
    /// A one-dimensional array of a resolved scalar type.
    Array {
        /// ClickHouse element name before applying Nullable.
        element: &'static str,
        /// Whether an element may be NULL.
        nullable: bool,
        /// DuckDB element type.
        target: &'static str,
    },
    /// `UInt8` to `UInt128` and `Int8` to `Int128`: an integer of `bits` bits, two's complement when signed.
    Integer {
        /// Whether the type is signed.
        signed: bool,
        /// 8, 16, 32, 64 or 128.
        bits: u8,
    },
    /// `Float32`.
    Float32,
    /// `Float64`.
    Float64,
    /// `Decimal(p, s)`, of at most 38 digits.
    Decimal {
        /// The digits every value fits, 1 to 38.
        precision: u8,
        /// The digits after the point.
        scale: u8,
    },
    /// `Bool`, which ClickHouse stores as a `UInt8` of 0 or 1.
    Bool,
    /// `String`, bytes compared bytewise.
    String,
    /// `FixedString(n)`: `n` bytes, padded with zero bytes.
    FixedString {
        /// The length.
        length: u32,
    },
    /// `Date`: days since 1970, up to 2149-06-06.
    Date,
    /// `Date32`: days from 1900-01-01 to 2299-12-31.
    Date32,
    /// `DateTime`: seconds since 1970 as a `UInt32`, shown in the session's zone, UTC here.
    DateTime,
    /// `DateTime64(p)` with `p` of at most 6, shown in UTC.
    DateTime64 {
        /// The digits after the second.
        precision: u8,
    },
    /// `DateTime('Z')` in a zone `Z` the conversion takes: an instant in whole seconds, shown in `Z`.
    ZonedDateTime {
        /// The zone, as ClickHouse names it.
        zone: &'static str,
    },
    /// `DateTime64(p, 'Z')` in a zone `Z` the conversion takes, `p` at most 6: an instant, shown in `Z`.
    ZonedDateTime64 {
        /// The digits after the second.
        precision: u8,
        /// The zone, as ClickHouse names it.
        zone: &'static str,
    },
    /// `UUID`.
    Uuid,
    /// `Nothing`, the type of a bare `NULL`.
    Nothing,
}

impl ClickHouseType {
    /// The integer type of `bits` bits.
    pub fn integer(signed: bool, bits: u8) -> Self {
        Self::Integer { signed, bits }
    }

    /// The type without its time zone: `DateTime` for a zoned `DateTime`, `DateTime64(p)` for a zoned `DateTime64(p)`, any other type itself.
    pub fn naive(&self) -> Self {
        match *self {
            Self::ZonedDateTime { .. } => Self::DateTime,
            Self::ZonedDateTime64 { precision, .. } => Self::DateTime64 { precision },
            ref other => other.clone(),
        }
    }

    /// Whether the type is a zoned `DateTime` or `DateTime64`, its DuckDB value a `TIMESTAMPTZ`.
    pub fn is_zoned(&self) -> bool {
        matches!(
            self,
            Self::ZonedDateTime { .. } | Self::ZonedDateTime64 { .. }
        )
    }

    /// The DuckDB type holding the same values.
    pub fn duckdb_name(&self) -> String {
        match *self {
            Self::Map(ref names) => names.1.clone(),
            Self::Tuple(ref fields) => {
                let types: Vec<_> = fields.iter().map(|(ty, _)| ty.duckdb_name()).collect();
                format!("STRUCT({})", types.join(", "))
            }
            Self::Array { target, .. } => format!("{target}[]"),
            Self::Integer { signed, bits } => {
                let name = match bits {
                    8 => "TINYINT",
                    16 => "SMALLINT",
                    32 => "INTEGER",
                    64 => "BIGINT",
                    _ => "HUGEINT",
                };
                match signed {
                    true => name.to_owned(),
                    false => format!("U{name}"),
                }
            }
            Self::Float32 => "FLOAT".to_owned(),
            Self::Float64 => "DOUBLE".to_owned(),
            Self::Decimal { precision, scale } => format!("DECIMAL({precision}, {scale})"),
            Self::Bool => "BOOLEAN".to_owned(),
            Self::String | Self::FixedString { .. } => "VARCHAR".to_owned(),
            Self::Date | Self::Date32 => "DATE".to_owned(),
            Self::DateTime | Self::DateTime64 { .. } => "TIMESTAMP".to_owned(),
            Self::ZonedDateTime { .. } | Self::ZonedDateTime64 { .. } => "TIMESTAMPTZ".to_owned(),
            Self::Uuid => "UUID".to_owned(),
            Self::Nothing => "\"NULL\"".to_owned(),
        }
    }

    /// The ClickHouse name of the type as a recording's metadata canonicalises it: upper case, without spaces.
    pub fn name(&self) -> String {
        match *self {
            Self::Tuple(_) | Self::Map(_) => self.written().replace(' ', "").to_ascii_uppercase(),
            Self::Array { .. } => self.written().to_ascii_uppercase(),
            Self::Integer { signed, bits } => match signed {
                true => format!("INT{bits}"),
                false => format!("UINT{bits}"),
            },
            Self::Float32 => "FLOAT32".to_owned(),
            Self::Float64 => "FLOAT64".to_owned(),
            Self::Decimal { precision, scale } => format!("DECIMAL({precision},{scale})"),
            Self::Bool => "BOOL".to_owned(),
            Self::String => "STRING".to_owned(),
            Self::FixedString { length } => format!("FIXEDSTRING({length})"),
            Self::Date => "DATE".to_owned(),
            Self::Date32 => "DATE32".to_owned(),
            Self::DateTime => "DATETIME".to_owned(),
            Self::DateTime64 { precision } => format!("DATETIME64({precision})"),
            Self::ZonedDateTime { zone } => format!("DATETIME('{}')", zone.to_ascii_uppercase()),
            Self::ZonedDateTime64 { precision, zone } => {
                format!("DATETIME64({precision},'{}')", zone.to_ascii_uppercase())
            }
            Self::Uuid => "UUID".to_owned(),
            Self::Nothing => "NOTHING".to_owned(),
        }
    }

    /// The type as ClickHouse writes it, as a cast's target or an error names it.
    pub fn written(&self) -> String {
        match *self {
            Self::Map(ref names) => names.0.clone(),
            Self::Tuple(ref fields) => {
                let types: Vec<_> = fields
                    .iter()
                    .map(|(ty, nullable)| match nullable {
                        true => format!("Nullable({})", ty.written()),
                        false => ty.written(),
                    })
                    .collect();
                format!("Tuple({})", types.join(", "))
            }
            Self::Array {
                element, nullable, ..
            } => match nullable {
                true => format!("Array(Nullable({element}))"),
                false => format!("Array({element})"),
            },
            Self::Integer { signed, bits } => match signed {
                true => format!("Int{bits}"),
                false => format!("UInt{bits}"),
            },
            Self::Float32 => "Float32".to_owned(),
            Self::Float64 => "Float64".to_owned(),
            Self::Decimal { precision, scale } => format!("Decimal({precision}, {scale})"),
            Self::Bool => "Bool".to_owned(),
            Self::String => "String".to_owned(),
            Self::FixedString { length } => format!("FixedString({length})"),
            Self::Date => "Date".to_owned(),
            Self::Date32 => "Date32".to_owned(),
            Self::DateTime => "DateTime".to_owned(),
            Self::DateTime64 { precision } => format!("DateTime64({precision})"),
            Self::ZonedDateTime { zone } => format!("DateTime('{zone}')"),
            Self::ZonedDateTime64 { precision, zone } => {
                format!("DateTime64({precision}, '{zone}')")
            }
            Self::Uuid => "UUID".to_owned(),
            Self::Nothing => "Nothing".to_owned(),
        }
    }

    /// Whether the type is a signed integer, `None` for other types.
    pub fn signed(&self) -> Option<bool> {
        match *self {
            Self::Integer { signed, .. } => Some(signed),
            _ => None,
        }
    }

    /// The bits of an integer type, `None` for other types.
    pub fn bits(&self) -> Option<u8> {
        match *self {
            Self::Integer { bits, .. } => Some(bits),
            _ => None,
        }
    }

    /// The smallest and largest value of an integer type of at most 64 bits, `None` for other types.
    pub fn range(&self) -> Option<(i128, i128)> {
        match *self {
            Self::Integer { signed: true, bits } if bits <= MAX_INTEGER_BITS => {
                Some((-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1))
            }
            Self::Integer {
                signed: false,
                bits,
            } if bits <= MAX_INTEGER_BITS => Some((0, (1i128 << bits) - 1)),
            Self::Bool => Some((0, 1)),
            _ => None,
        }
    }

    /// Whether the type is a float.
    pub fn is_float(&self) -> bool {
        matches!(self, Self::Float32 | Self::Float64)
    }

    /// Whether the type is text: `String` or `FixedString`.
    pub fn is_text(&self) -> bool {
        matches!(self, Self::String | Self::FixedString { .. })
    }

    /// Whether the type is a number: an integer of at most 64 bits, a float or a decimal.
    pub fn is_number(&self) -> bool {
        self.range().is_some() && *self != Self::Bool
            || self.is_float()
            || matches!(self, Self::Decimal { .. })
    }
}

/// DuckDB SQL for one ClickHouse statement, and what the conversion relied on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Converted {
    /// The DuckDB SQL.
    pub sql: String,
    /// Each result column's name and ClickHouse type.
    pub columns: Vec<(String, ClickHouseType)>,
    /// Typed sites in the emitted SQL, in registration order.
    #[serde(skip)]
    pub step_sites: Vec<StepSite>,
    /// Ordered type signatures required for route credit.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<String>,
    /// The rules applied.
    pub provenance: Provenance,
}

/// One converted expression: its DuckDB SQL, whose DuckDB type is always its ClickHouse type's, and that type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Emitted {
    /// The DuckDB SQL, parenthesised wherever precedence could change its reading.
    pub(crate) sql: String,
    /// The ClickHouse type.
    pub(crate) data_type: ClickHouseType,
    /// Whether the type is `Nullable`, so the value may be NULL.
    pub(crate) nullable: bool,
    /// The constant the expression is, when conversion knows it.
    pub(crate) literal: Option<Literal>,
    /// For a `UInt8` of 0 or 1 a predicate gives, the DuckDB BOOLEAN it is, which conditions read in place of `sql`.
    pub(crate) condition: Option<String>,
    /// The least and greatest of its non-NULL values truncated toward zero, when conversion knows them all to be finite numbers.
    pub(crate) bounds: Option<(i128, i128)>,
}

impl Emitted {
    /// `sql` of `data_type`, `Nullable` or not, with nothing else known.
    pub(crate) fn typed(sql: String, data_type: ClickHouseType, nullable: bool) -> Self {
        Self {
            sql,
            data_type,
            nullable,
            literal: None,
            condition: None,
            bounds: None,
        }
    }
}

/// A constant known at convert time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Literal {
    /// An integer.
    Integer(i128),
    /// A float, by its bits.
    Float(u64),
    /// A string's bytes.
    Text(String),
}
