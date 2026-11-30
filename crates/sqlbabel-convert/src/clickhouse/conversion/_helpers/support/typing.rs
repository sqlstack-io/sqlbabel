//! ClickHouse types as written, the result types of its numeric operators, and values moved between DuckDB types.

use crate::clickhouse::conversion::constants::{
    DECIMAL32_PRECISION, DECIMAL64_PRECISION, MAX_DATETIME64_PRECISION, MAX_DECIMAL_PRECISION,
    MAX_INTEGER_BITS,
};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted};

/// The type `text` writes and whether it is `Nullable`, `LowCardinality` read through; `None` for a type no rule holds.
pub(crate) fn parsed_type(text: &str) -> Option<(ClickHouseType, bool)> {
    let text = text.trim();
    if let Some(inner) = wrapped(text, "Nullable") {
        let (data_type, nullable) = parsed_type(inner)?;
        return (!nullable).then_some((data_type, true));
    }
    if let Some(inner) = wrapped(text, "LowCardinality") {
        return parsed_type(inner).filter(|(data_type, _)| data_type.is_text());
    }
    let integer = |signed: bool, bits: u8| Some((ClickHouseType::integer(signed, bits), false));
    let plain = |data_type: ClickHouseType| Some((data_type, false));
    match text {
        "UInt8" => return integer(false, 8),
        "UInt16" => return integer(false, 16),
        "UInt32" => return integer(false, 32),
        "UInt64" => return integer(false, 64),
        "UInt128" => return integer(false, 128),
        "Int8" => return integer(true, 8),
        "Int16" => return integer(true, 16),
        "Int32" => return integer(true, 32),
        "Int64" => return integer(true, 64),
        "Int128" => return integer(true, 128),
        "Float32" => return plain(ClickHouseType::Float32),
        "Float64" => return plain(ClickHouseType::Float64),
        "String" => return plain(ClickHouseType::String),
        "Date" => return plain(ClickHouseType::Date),
        "Date32" => return plain(ClickHouseType::Date32),
        "DateTime" => return plain(ClickHouseType::DateTime),
        "DateTime64" => return plain(ClickHouseType::DateTime64 { precision: 3 }),
        "UUID" => return plain(ClickHouseType::Uuid),
        _ => {}
    }
    let upper: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_uppercase();
    let alias = match upper.as_str() {
        "TINYINT" | "TINYINT SIGNED" | "INT1" => ClickHouseType::integer(true, 8),
        "TINYINT UNSIGNED" | "INT1 UNSIGNED" => ClickHouseType::integer(false, 8),
        "SMALLINT" | "SMALLINT SIGNED" => ClickHouseType::integer(true, 16),
        "SMALLINT UNSIGNED" => ClickHouseType::integer(false, 16),
        "INT" | "INTEGER" | "INT SIGNED" | "INTEGER SIGNED" | "MEDIUMINT" => {
            ClickHouseType::integer(true, 32)
        }
        "INT UNSIGNED" | "INTEGER UNSIGNED" | "MEDIUMINT UNSIGNED" => {
            ClickHouseType::integer(false, 32)
        }
        "BIGINT" | "BIGINT SIGNED" => ClickHouseType::integer(true, 64),
        "BIGINT UNSIGNED" => ClickHouseType::integer(false, 64),
        "FLOAT" | "REAL" => ClickHouseType::Float32,
        "DOUBLE" | "DOUBLE PRECISION" => ClickHouseType::Float64,
        "TEXT" | "VARCHAR" | "CHAR" => ClickHouseType::String,
        "BOOL" | "BOOLEAN" => ClickHouseType::Bool,
        "DECIMAL" => ClickHouseType::Decimal {
            precision: 10,
            scale: 0,
        },
        _ => return parameterised(text),
    };
    plain(alias)
}

/// A type with arguments: `Decimal(p, s)`, `DecimalN(s)`, `FixedString(n)` or `DateTime64(p)`.
fn parameterised(text: &str) -> Option<(ClickHouseType, bool)> {
    let open = text.find('(')?;
    let name = text[..open].trim();
    let arguments: Vec<&str> = text[open + 1..]
        .strip_suffix(')')?
        .split(',')
        .map(str::trim)
        .collect();
    let Ok(numbers) = arguments
        .iter()
        .map(|argument| argument.parse::<u32>())
        .collect::<Result<Vec<u32>, _>>()
    else {
        return None;
    };
    let decimal = |precision: u32, scale: u32| {
        (precision >= 1 && precision <= u32::from(MAX_DECIMAL_PRECISION) && scale <= precision)
            .then_some(ClickHouseType::Decimal {
                precision: precision as u8,
                scale: scale as u8,
            })
    };
    let upper = name.to_ascii_uppercase();
    let data_type = match (upper.as_str(), name, numbers.as_slice()) {
        ("DECIMAL" | "NUMERIC", _, [precision]) => decimal(*precision, 0)?,
        ("DECIMAL" | "NUMERIC", _, [precision, scale]) => decimal(*precision, *scale)?,
        (_, "Decimal32", [scale]) => decimal(DECIMAL32_PRECISION, *scale)?,
        (_, "Decimal64", [scale]) => decimal(DECIMAL64_PRECISION, *scale)?,
        (_, "Decimal128", [scale]) => decimal(u32::from(MAX_DECIMAL_PRECISION), *scale)?,
        (_, "FixedString", [length]) if *length >= 1 => {
            ClickHouseType::FixedString { length: *length }
        }
        (_, "DateTime64", [precision]) if *precision <= MAX_DATETIME64_PRECISION => {
            ClickHouseType::DateTime64 {
                precision: *precision as u8,
            }
        }
        _ => return None,
    };
    Some((data_type, false))
}

/// The argument of `name(...)` when `text` is that, `None` otherwise.
fn wrapped<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.strip_prefix(name)?
        .trim_start()
        .strip_prefix('(')?
        .strip_suffix(')')
}

/// The result type ClickHouse gives `+`, `-`, `*`, `/`, `intDiv` or `%` of two numbers, `None` where no rule computes it.
pub(crate) fn arithmetic_type(
    operator: &str,
    left: ClickHouseType,
    right: ClickHouseType,
) -> Option<ClickHouseType> {
    if left.is_float() || right.is_float() {
        return match operator {
            "intDiv" => match (left, right.bits().is_some() || right.is_float()) {
                (ClickHouseType::Float32, true) => Some(ClickHouseType::integer(true, 32)),
                (ClickHouseType::Float64, true) => Some(ClickHouseType::integer(true, 64)),
                (ClickHouseType::Integer { bits, .. }, _) if bits <= MAX_INTEGER_BITS => {
                    Some(ClickHouseType::integer(true, bits))
                }
                _ => None,
            },
            _ if left.is_number() && right.is_number() => Some(ClickHouseType::Float64),
            _ => None,
        };
    }
    let (
        ClickHouseType::Integer {
            signed: left_signed,
            bits: left_bits,
        },
        ClickHouseType::Integer {
            signed: right_signed,
            bits: right_bits,
        },
    ) = (left, right)
    else {
        return None;
    };
    if left_bits > MAX_INTEGER_BITS || right_bits > MAX_INTEGER_BITS {
        return None;
    }
    let either_signed = left_signed || right_signed;
    let doubled = |bits: u8| (bits * 2).min(64);
    Some(match operator {
        "+" | "*" => ClickHouseType::integer(either_signed, doubled(left_bits.max(right_bits))),
        "-" => ClickHouseType::integer(true, doubled(left_bits.max(right_bits))),
        "/" => ClickHouseType::Float64,
        "intDiv" => ClickHouseType::integer(either_signed, left_bits),
        "%" => match left_signed {
            true => ClickHouseType::integer(true, doubled(right_bits)),
            false => ClickHouseType::integer(false, right_bits),
        },
        _ => return None,
    })
}

/// The type ClickHouse finds for values of `types` together, as `if`, `multiIf`, `CASE` and `greatest` do; `None` where it has none or makes a `Variant`.
pub(crate) fn supertype(types: &[ClickHouseType]) -> Option<ClickHouseType> {
    let mut types = types
        .iter()
        .copied()
        .filter(|data_type| *data_type != ClickHouseType::Nothing);
    let first = types.next()?;
    types.try_fold(first, joined)
}

/// The supertype of two types.
fn joined(left: ClickHouseType, right: ClickHouseType) -> Option<ClickHouseType> {
    if left == right {
        return Some(left);
    }
    match (left, right) {
        (
            ClickHouseType::Integer {
                signed: left_signed,
                bits: left_bits,
            },
            ClickHouseType::Integer {
                signed: right_signed,
                bits: right_bits,
            },
        ) if left_bits <= MAX_INTEGER_BITS && right_bits <= MAX_INTEGER_BITS => {
            if left_signed == right_signed {
                return Some(ClickHouseType::integer(
                    left_signed,
                    left_bits.max(right_bits),
                ));
            }
            let (signed_bits, unsigned_bits) = match left_signed {
                true => (left_bits, right_bits),
                false => (right_bits, left_bits),
            };
            match (
                signed_bits > unsigned_bits,
                unsigned_bits < MAX_INTEGER_BITS,
            ) {
                (true, _) => Some(ClickHouseType::integer(true, signed_bits)),
                (false, true) => Some(ClickHouseType::integer(true, unsigned_bits * 2)),
                (false, false) => None,
            }
        }
        (ClickHouseType::Float64, ClickHouseType::Float32)
        | (ClickHouseType::Float32, ClickHouseType::Float64) => Some(ClickHouseType::Float64),
        (float, ClickHouseType::Integer { bits, .. })
        | (ClickHouseType::Integer { bits, .. }, float)
            if float.is_float() =>
        {
            match (float, bits) {
                (ClickHouseType::Float32, ..=16) => Some(ClickHouseType::Float32),
                (_, ..=32) => Some(ClickHouseType::Float64),
                _ => None,
            }
        }
        (left, right) if left.is_text() && right.is_text() => Some(ClickHouseType::String),
        _ => None,
    }
}

/// `value` as DuckDB SQL of `target`'s DuckDB type: as it is when the types match, an integer constant as its digits where it fits, else cast; `value` must hold only values `target` holds.
pub(crate) fn coerced(value: &Emitted, target: ClickHouseType) -> String {
    if value.data_type.duckdb_name() == target.duckdb_name() {
        return value.sql.clone();
    }
    format!("CAST({} AS {})", value.sql, target.duckdb_name())
}

/// Whether every value of `from` is one `to` holds exactly.
pub(crate) fn holds(to: ClickHouseType, from: ClickHouseType) -> bool {
    match (to.range(), from.range()) {
        (Some((to_low, to_high)), Some((from_low, from_high))) => {
            to_low <= from_low && from_high <= to_high
        }
        _ => to == from,
    }
}
