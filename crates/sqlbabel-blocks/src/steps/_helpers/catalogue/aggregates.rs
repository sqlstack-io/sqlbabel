//! Whole-group integer reductions. NULL rows do not contribute to the aggregate.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::INTEGER_REDUCTION;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::INTEGER_AGGREGATE_ID;
use crate::steps::models::{ArrayStep, ElementKind, ScalarOperand, TypedStep};

impl ScalarOperand {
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
            _ => {
                let width = if matches!(name, "sumWithOverflow") {
                    bits
                } else {
                    64
                };
                let modulus = 1_i128 << width;
                let offset = if signed { modulus / 2 } else { 0 };
                format!(
                    "(((sum({x}::HUGEINT) % {modulus} + {modulus} + {offset}) % {modulus}) - {offset})"
                )
            }
        };
        let cast = format!("CAST({reduction} AS {target})");
        let empty = match name {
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
