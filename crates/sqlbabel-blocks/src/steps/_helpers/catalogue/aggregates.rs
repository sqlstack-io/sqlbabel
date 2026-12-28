//! Whole-group integer reductions. NULL rows do not contribute to the aggregate.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::INTEGER_REDUCTION;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::{HLL_SMALL_CAPACITY, INTEGER_AGGREGATE_ID};
use crate::steps::models::{ArrayStep, ElementKind, ScalarOperand, TypedStep};

fn wrapped_sum(x: &str, signed: bool, width: u8) -> String {
    let modulus = 1_i128 << width;
    let offset = if signed { modulus / 2 } else { 0 };
    format!("(((sum({x}::HUGEINT) % {modulus} + {modulus} + {offset}) % {modulus}) - {offset})")
}

impl ScalarOperand {
    /// The combined estimators keep the full byte domain before sampling; HLL12 stores its first sixteen keys verbatim.
    pub fn small_distinct(
        self,
        name: &str,
        sql: &str,
        rows: usize,
        log: &ProvenanceLog,
    ) -> Option<(String, u8, bool)> {
        let (domain, bits, nullable) = match (name, self.kind) {
            (
                "uniqCombined" | "uniqCombined64",
                ElementKind::Integer {
                    signed: false,
                    bits: 8,
                },
            ) => ("full_byte_domain", 64, self.nullable),
            (
                "groupBitmap",
                ElementKind::Integer {
                    signed: false,
                    bits: 32,
                },
            ) if rows <= u32::MAX as usize => ("rows<=4294967295", 32, self.nullable),
            (
                "uniqHLL12",
                ElementKind::Integer {
                    signed: false,
                    bits: 32,
                },
            ) if rows <= HLL_SMALL_CAPACITY => ("rows<=16", 64, false),
            _ => return None,
        };
        let result = Self {
            kind: ElementKind::Integer {
                signed: false,
                bits,
            },
            nullable,
        }
        .family();
        let signature = format!("Aggregate({name},{},{domain})->{result}", self.family());
        let step = TypedStep {
            id: INTEGER_AGGREGATE_ID,
            block: INTEGER_REDUCTION,
        };
        let (site, marked) = step.open(vec![signature], &[sql], log);
        let target = match bits {
            32 => "UINTEGER",
            _ => "UBIGINT",
        };
        let count = format!("count(DISTINCT {})::{target}", marked[0]);
        let value = if nullable {
            format!("nullif({count},0::{target})")
        } else {
            count
        };
        Some((closed(site, &value, log), bits, nullable))
    }

    /// The sum and count are both non-null even when there are no contributing rows.
    pub fn sum_count(self, name: &str, sql: &str, log: &ProvenanceLog) -> Option<(String, bool)> {
        let ElementKind::Integer {
            signed,
            bits: 8 | 16 | 32 | 64,
        } = self.kind
        else {
            return None;
        };
        if !matches!(name, "sumCount") {
            return None;
        }
        let (family, target) = if signed {
            ("Int64", "BIGINT")
        } else {
            ("UInt64", "UBIGINT")
        };
        let signature = format!(
            "Aggregate(sumCount,{})->Tuple({family},UInt64)",
            self.family()
        );
        let step = TypedStep {
            id: INTEGER_AGGREGATE_ID,
            block: INTEGER_REDUCTION,
        };
        let (site, marked) = step.open(vec![signature], &[sql], log);
        let sum = wrapped_sum(&marked[0], signed, 64);
        let result = format!(
            "row(CAST(coalesce({sum},0) AS {target}),count({})::UBIGINT)",
            marked[0]
        );
        Some((closed(site, &result, log), signed))
    }

    /// Keep the result width and nullability in the signature, including narrow wrapping sums.
    pub fn integer_aggregate(
        self,
        name: &str,
        sql: &str,
        log: &ProvenanceLog,
    ) -> Option<(String, Self)> {
        let ElementKind::Integer {
            signed,
            bits: bits @ (8 | 16 | 32 | 64),
        } = self.kind
        else {
            return None;
        };
        let output = match name {
            "avg" => Self {
                kind: ElementKind::Float64,
                nullable: self.nullable,
            },
            "count" | "uniqExact" => Self {
                kind: ElementKind::Integer {
                    signed: false,
                    bits: 64,
                },
                nullable: false,
            },
            "min" | "max" | "groupBitOr" | "groupBitXor" | "groupBitAnd" | "BIT_OR" | "BIT_AND"
            | "BIT_XOR" | "sumWithOverflow" => self,
            "singleValueOrNull" => Self {
                nullable: true,
                ..self
            },
            "sum" | "sumOrDefault" | "sumOrNull" => Self {
                kind: ElementKind::Integer { signed, bits: 64 },
                nullable: self.nullable || matches!(name, "sumOrNull"),
            },
            _ => return None,
        };
        let Ok(array) = ArrayStep::resolve(&[output]) else {
            return None;
        };
        let target = array.target;
        let signature = format!("Aggregate({name},{})->{}", self.family(), output.family());
        let step = TypedStep {
            id: INTEGER_AGGREGATE_ID,
            block: INTEGER_REDUCTION,
        };
        let (site, marked) = step.open(vec![signature], &[sql], log);
        let x = &marked[0];
        let reduction = match name {
            "count" => format!("count({x})"),
            "uniqExact" => format!("count(DISTINCT {x})"),
            "min" | "max" => format!("{name}({x})"),
            "groupBitOr" | "BIT_OR" => format!("bit_or({x})"),
            "groupBitAnd" | "BIT_AND" => format!("bit_and({x})"),
            "groupBitXor" | "BIT_XOR" => format!("bit_xor({x})"),
            "singleValueOrNull" => format!("CASE WHEN min({x}) = max({x}) THEN min({x}) END"),
            "avg" => {
                let integer = if signed { "BIGINT" } else { "UBIGINT" };
                let sum = wrapped_sum(x, signed, 64);
                format!("CAST({sum} AS {integer})::DOUBLE / count({x})::DOUBLE")
            }
            "sumWithOverflow" => wrapped_sum(x, signed, bits),
            _ => wrapped_sum(x, signed, 64),
        };
        let cast = format!("CAST({reduction} AS {target})");
        let empty = match name {
            "avg" => "'NaN'::DOUBLE".to_owned(),
            "groupBitAnd" | "BIT_AND" => format!("~ CAST(0 AS {target})"),
            _ => format!("CAST(0 AS {target})"),
        };
        let result = if output.nullable {
            cast
        } else {
            format!("coalesce({cast}, {empty})")
        };
        Some((closed(site, &result, log), output))
    }
}
