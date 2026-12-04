//! PostgreSQL type names read from the tree, and the casts DuckDB performs the same way.

use serde_json::Value;
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::range_types::marked_subtype;
use crate::postgres::conversion::_helpers::support::tree::{field, understood};
use crate::postgres::conversion::constants::{
    ARRAY_TYPE, CHARACTER_TYPE, DOUBLE_EXACT_DIGITS, MAX_DECIMAL_PRECISION,
    MAX_TIMESTAMP_PRECISION, RANGE_TYPE, VARYING_BITS_TYPE,
};
use crate::postgres::conversion::models::{Net, PostgresType, Shape, Subtype};

/// The network types a cast names.
const NETWORK_TYPES: [Net; 4] = [Net::Inet, Net::Cidr, Net::Macaddr, Net::Macaddr8];

/// What a cast converts to: a type with fixed values, or plain `numeric`, whose scale each value keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CastTarget {
    /// A type whose DuckDB counterpart holds every value the same way.
    Exact(PostgresType),
    /// `numeric` without a precision.
    Numeric,
    /// `bit(n)`, or `bit varying` with or without a length.
    Bits {
        /// The length the cast cuts to, and for `bit(n)` pads to.
        length: Option<u32>,
        /// Whether the target is `bit varying`.
        varying: bool,
    },
}

impl CastTarget {
    /// The PostgreSQL name of the target.
    pub(crate) fn name(self) -> String {
        match self {
            Self::Exact(data_type) => data_type.name(),
            Self::Numeric => "NUMERIC".to_owned(),
            Self::Bits {
                length: Some(length),
                varying,
            } => PostgresType::Bit {
                varying,
                length: Some(length),
            }
            .name(),
            Self::Bits { varying, .. } => PostgresType::Bit {
                varying,
                length: None,
            }
            .name(),
        }
    }
}

/// For `timestamp(p)` or `timestamp(p) with time zone` with `p` from 0 to 6: the type without its precision, and `p`.
pub(crate) fn timestamp_precision(payload: &Value) -> Option<(PostgresType, u32)> {
    if payload.get("data_type").and_then(Value::as_str) != Some("timestamp") {
        return None;
    }
    let precision = payload.get("precision")?.as_u64()?;
    let digits = (0..=MAX_TIMESTAMP_PRECISION).find(|digits| u64::from(*digits) == precision)?;
    let data_type = match payload.get("timezone").and_then(Value::as_bool) {
        Some(true) => PostgresType::Timestamptz,
        _ => PostgresType::Timestamp,
    };
    Some((data_type, digits))
}

/// The cast target a serialised data type names, or a refusal for a type no rule maps. An array type is read as PostgreSQL reads it, ignoring its sizes and count of dimensions: `int[3]` and `int[][]` are `int[]`.
pub(crate) fn cast_target(node: &Value) -> Result<CastTarget, Refusal> {
    let name = node
        .get("data_type")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_owned();
    let refusal = |reason: &str| missing(cast_construct(&name), reason.to_owned());
    let payload = understood(
        node,
        "data_type",
        &[
            "data_type",
            "precision",
            "scale",
            "length",
            "real_spelling",
            "integer_spelling",
            "spelling",
            "name",
            "element_type",
            "timezone",
            "unit",
            "dimension",
            RANGE_TYPE,
        ],
    )
    .map_err(|_| refusal("no rule maps this type to DuckDB"))?;
    let number = |key: &str| field(payload, key).as_u64();
    let exact = |data_type: PostgresType| Ok(CastTarget::Exact(data_type));
    if let "bit" | "var_bit" = name.as_str() {
        let length = match number("length").map(u32::try_from) {
            None => None,
            Some(Ok(length)) if length > 0 => Some(length),
            Some(_) => return Err(refusal("a bit string length outside 1 to 2^32 - 1")),
        };
        return Ok(CastTarget::Bits {
            length,
            varying: name == VARYING_BITS_TYPE,
        });
    }
    if name == CHARACTER_TYPE {
        return match number("length").map(u32::try_from) {
            Some(Ok(length)) if length > 0 => exact(PostgresType::Bpchar {
                length,
                declared: true,
            }),
            _ => Err(refusal(
                "no rule converts a character type without a length from 1 to 2^32 - 1",
            )),
        };
    }
    if name == ARRAY_TYPE {
        let mut element = field(payload, "element_type");
        while element.get("data_type").and_then(Value::as_str) == Some(ARRAY_TYPE) {
            element = element.get("element_type").unwrap_or(&Value::Null);
        }
        return match element.get("data_type").and_then(Value::as_str) {
            Some("int") => exact(PostgresType::IntegerArray),
            Some("text") => exact(PostgresType::TextArray),
            _ => Err(refusal("no rule maps this array type to DuckDB")),
        };
    }
    if number("length").is_some() {
        return Err(refusal(
            "no rule converts a length, which PostgreSQL truncates or pads to",
        ));
    }
    match name.as_str() {
        "boolean" => exact(PostgresType::Boolean),
        "small_int" => exact(PostgresType::SmallInt),
        "int" => exact(PostgresType::Integer),
        "big_int" => exact(PostgresType::BigInt),
        "double" => exact(PostgresType::Double),
        "float" if field(payload, "real_spelling").as_bool() == Some(true) => {
            exact(PostgresType::Real)
        }
        "text" => exact(PostgresType::Text),
        "var_char" => exact(PostgresType::Varchar),
        "date" => exact(PostgresType::Date),
        "timestamp" | "time" if number("precision").is_some() => Err(refusal(
            "no rule rounds to a precision, which PostgreSQL rounds the fraction to",
        )),
        "timestamp" => match field(payload, "timezone").as_bool() {
            Some(true) => exact(PostgresType::Timestamptz),
            _ => exact(PostgresType::Timestamp),
        },
        "time" => match field(payload, "timezone").as_bool() {
            Some(true) => exact(PostgresType::Timetz),
            _ => exact(PostgresType::Time),
        },
        "interval" if !field(payload, "unit").is_null() => Err(refusal(
            "no rule converts an interval's fields, which PostgreSQL truncates to",
        )),
        "interval" => exact(PostgresType::Interval),
        "uuid" => exact(PostgresType::Uuid),
        "json" => exact(PostgresType::Json),
        "json_b" => exact(PostgresType::Jsonb),
        "custom" if let Some(sub) = payload.get(RANGE_TYPE).and_then(marked_subtype) => {
            exact(PostgresType::Range(sub))
        }
        "custom" => match field(payload, "name").as_str() {
            Some("bytea") => exact(PostgresType::Bytea),
            Some("name") => exact(PostgresType::Name),
            Some("jsonpath") => exact(PostgresType::JsonPath),
            Some("money") => exact(PostgresType::Money),
            Some(name)
                if let Some(net) = NETWORK_TYPES.iter().find(|net| net.sql_name() == name) =>
            {
                exact(PostgresType::Network(*net))
            }
            Some(name)
                if let Some(sub) = Subtype::ALL.iter().find(|sub| sub.range_name() == name) =>
            {
                exact(PostgresType::Range(*sub))
            }
            Some(name)
                if let Some(sub) = Subtype::ALL
                    .iter()
                    .find(|sub| sub.multirange_name() == name) =>
            {
                exact(PostgresType::Multirange(*sub))
            }
            Some("char" | "\"char\"") => exact(PostgresType::Char),
            Some("pg_lsn") => exact(PostgresType::Lsn),
            Some("tsvector") => exact(PostgresType::TsVector),
            Some("tsquery") => exact(PostgresType::TsQuery),
            Some("xml") => exact(PostgresType::Xml),
            Some("xid8") => exact(PostgresType::Xid8),
            Some("oid") => exact(PostgresType::Oid),
            Some("pg_snapshot") => exact(PostgresType::Snapshot { txid: false }),
            Some("txid_snapshot") => exact(PostgresType::Snapshot { txid: true }),
            Some(name) => match Shape::ALL.iter().find(|shape| shape.sql_name() == name) {
                Some(shape) => exact(PostgresType::Geometric(*shape)),
                None => Err(refusal("no rule maps this type to DuckDB")),
            },
            _ => Err(refusal("no rule maps this type to DuckDB")),
        },
        "decimal" => match (number("precision"), number("scale")) {
            (None, None) => Ok(CastTarget::Numeric),
            (Some(precision), scale) => {
                let scale = scale.unwrap_or(0);
                match (u8::try_from(precision), u8::try_from(scale)) {
                    (Ok(precision), Ok(scale))
                        if (1..=MAX_DECIMAL_PRECISION).contains(&precision)
                            && scale <= precision =>
                    {
                        exact(PostgresType::Numeric {
                            precision,
                            scale,
                            declared: true,
                            uniform: true,
                        })
                    }
                    _ => Err(refusal(
                        "no rule converts a numeric precision above 38 or a scale outside 0 to the precision",
                    )),
                }
            }
            (None, Some(_)) => Err(refusal("a scale without a precision")),
        },
        _ => Err(refusal("no rule maps this type to DuckDB")),
    }
}

/// The construct of a cast to the parser's type `name`, as the statement's constructs name it: `text` and `varchar` VARCHAR, `bit` BOOLEAN.
pub(crate) fn cast_construct(name: &str) -> Construct {
    let classified = match name {
        "int" => "INT",
        "small_int" => "SMALLINT",
        "big_int" => "BIGINT",
        "decimal" => "DECIMAL",
        "double" => "DOUBLE",
        "float" => "FLOAT",
        "text" | "var_char" => "VARCHAR",
        "boolean" | "bit" => "BOOLEAN",
        "var_bit" => "VARBIT",
        "json" | "json_b" => "VARIANT",
        other => return Construct::new(ConstructFamily::Cast, other.to_ascii_uppercase()),
    };
    Construct::new(ConstructFamily::Cast, classified)
}

/// The parser's name of the type a cast converts to.
pub(crate) fn target_type_name(target: CastTarget) -> &'static str {
    match target {
        CastTarget::Numeric => "decimal",
        CastTarget::Bits { varying: true, .. } => "var_bit",
        CastTarget::Bits { varying: false, .. } => "bit",
        CastTarget::Exact(data_type) => match data_type {
            PostgresType::Boolean => "boolean",
            PostgresType::SmallInt => "small_int",
            PostgresType::Integer => "int",
            PostgresType::BigInt => "big_int",
            PostgresType::Numeric { .. } => "decimal",
            PostgresType::Real => "float",
            PostgresType::Double => "double",
            PostgresType::Text => "text",
            PostgresType::Varchar => "var_char",
            PostgresType::RegType => "regtype",
            PostgresType::Bytea
            | PostgresType::Name
            | PostgresType::Void
            | PostgresType::Record
            | PostgresType::JsonPath
            | PostgresType::Enum { .. }
            | PostgresType::Geometric(_)
            | PostgresType::Money
            | PostgresType::Network(_)
            | PostgresType::Range(_)
            | PostgresType::Multirange(_)
            | PostgresType::Lsn
            | PostgresType::TsVector
            | PostgresType::TsQuery
            | PostgresType::Xml
            | PostgresType::Xid8
            | PostgresType::Oid
            | PostgresType::Snapshot { .. }
            | PostgresType::Char => "custom",
            PostgresType::Bpchar { .. } => "char",
            PostgresType::IntegerArray
            | PostgresType::TextArray
            | PostgresType::NameArray
            | PostgresType::IntegerArrayText
            | PostgresType::TextArrayText => "array",
            PostgresType::Json | PostgresType::JsonText => "json",
            PostgresType::Jsonb => "json_b",
            PostgresType::Date => "date",
            PostgresType::Timestamp | PostgresType::Timestamptz => "timestamp",
            PostgresType::Time | PostgresType::Timetz => "time",
            PostgresType::Interval => "interval",
            PostgresType::Uuid => "uuid",
            PostgresType::Bit { varying: true, .. } => "var_bit",
            PostgresType::Bit { varying: false, .. } => "bit",
            PostgresType::Null => "unknown",
        },
    }
}

/// A missing-rule refusal of a cast to `target`, named by the target.
pub(crate) fn refused_cast(target: CastTarget, reason: String) -> Refusal {
    missing(cast_construct(target_type_name(target)), reason)
}

/// Whether DuckDB casts every value of `from` to `to` as PostgreSQL does, raising where it raises and rounding numbers to integers alike.
pub(crate) fn same_cast(from: PostgresType, to: PostgresType) -> bool {
    use PostgresType as T;
    match (from, to) {
        (T::Null, _) => true,
        (from, to) if from == to => true,
        (from, to) if (from.is_exact() || from.is_float()) && to.is_integral() => true,
        (from, T::Numeric { declared: true, .. }) if from.is_exact() => true,
        (from, T::Double | T::Real) if from.is_integral() => true,
        (T::Real, T::Double) => true,
        (T::Numeric { precision, .. }, T::Double) => usize::from(precision) <= DOUBLE_EXACT_DIGITS,
        (from, T::Text) if from.is_integral() => true,
        (T::Name | T::Varchar, T::Text) => true,
        (from, T::Name) if from.is_integral() => true,
        (T::Numeric { declared: true, .. } | T::Boolean | T::Date | T::Uuid, T::Text) => true,
        (T::Integer, T::Boolean) | (T::Boolean, T::Integer) => true,
        (T::Timetz, T::Time | T::Text) => true,
        (T::IntegerArray, T::TextArray) => true,
        _ => false,
    }
}

/// The wider of two integer types, `None` unless both are integers.
pub(crate) fn wider_integer(left: PostgresType, right: PostgresType) -> Option<PostgresType> {
    match (left.integer_digits(), right.integer_digits()) {
        (Some(left_digits), Some(right_digits)) if left_digits >= right_digits => Some(left),
        (Some(_), Some(_)) => Some(right),
        _ => None,
    }
}

/// An exact number's type as `numeric`: an integer as the digits it holds.
pub(crate) fn as_numeric(data_type: PostgresType) -> Option<(u8, u8)> {
    match data_type {
        PostgresType::Numeric {
            precision, scale, ..
        } => Some((precision, scale)),
        other => other.integer_digits().map(|digits| (digits, 0)),
    }
}

/// The `numeric` holding every value of both exact types, `None` when it needs more than 38 digits.
pub(crate) fn covering_numeric(left: PostgresType, right: PostgresType) -> Option<PostgresType> {
    let ((left_precision, left_scale), (right_precision, right_scale)) =
        (as_numeric(left)?, as_numeric(right)?);
    let scale = left_scale.max(right_scale);
    let precision = (left_precision - left_scale).max(right_precision - right_scale) + scale;
    let declared = left == right && matches!(left, PostgresType::Numeric { declared: true, .. });
    let uniform = left.value_scale() == Some(scale) && right.value_scale() == Some(scale);
    (precision <= MAX_DECIMAL_PRECISION).then_some(PostgresType::Numeric {
        precision,
        scale,
        declared,
        uniform,
    })
}
