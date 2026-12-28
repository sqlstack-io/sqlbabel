//! ClickHouse wide integer conversions on bounded inputs, without implicit float or text rounding.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::WIDE_INTEGER_CAST;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::WIDE_INTEGER_CAST_ID;
use crate::steps::models::{ElementKind, ScalarOperand, TypedStep, WideIntegerInput};

impl WideIntegerInput {
    /// Return SQL, signedness and nullability. Only ordinary conversions wrap negative values.
    pub fn convert(
        self,
        name: &str,
        sql: &str,
        nullable: bool,
        log: &ProvenanceLog,
    ) -> Option<(String, bool, bool)> {
        let (signed, mode) = if let Some(mode) = name.strip_prefix("toUInt128") {
            (false, mode)
        } else {
            (true, name.strip_prefix("toInt128")?)
        };
        let (family, guard) = match self {
            Self::Integer(s, bits @ (8 | 16 | 32 | 64)) if matches!(mode, "" | "OrDefault") => (
                ScalarOperand {
                    kind: ElementKind::Integer { signed: s, bits },
                    nullable: false,
                }
                .family(),
                "full",
            ),
            Self::Float64(lo, hi)
                if mode.is_empty() && lo >= -(1_i128 << 53) && hi <= 1_i128 << 53 =>
            {
                ("Float64".to_owned(), "abs<=2^53")
            }
            Self::String(0..=38) if matches!(mode, "OrNull" | "OrZero" | "OrDefault") => {
                ("String".to_owned(), "bytes<=38")
            }
            Self::FixedString(width @ 1..=38) if matches!(mode, "OrNull" | "OrZero") => {
                (format!("FixedString({width})"), "bytes<=38")
            }
            _ => return None,
        };
        let input = if nullable {
            format!("Nullable({family})")
        } else {
            family
        };
        let output = ScalarOperand {
            kind: ElementKind::Integer { signed, bits: 128 },
            nullable: matches!(mode, "OrNull") || (nullable && !matches!(mode, "OrDefault")),
        };
        let signature = format!("{name}({input},{guard})->{}", output.family());
        let step = TypedStep {
            id: WIDE_INTEGER_CAST_ID,
            block: WIDE_INTEGER_CAST,
        };
        let (site, marked) = step.open(vec![signature], &[sql], log);
        let x = &marked[0];
        let target = if signed { "HUGEINT" } else { "UHUGEINT" };
        let converted = match self {
            Self::Integer(..) | Self::Float64(..) => {
                let n = if matches!(self, Self::Float64(..)) {
                    format!("trunc({x})::HUGEINT")
                } else {
                    format!("{x}::HUGEINT")
                };
                if signed {
                    n
                } else if mode.is_empty() {
                    format!(
                        "CASE WHEN {n} < 0 THEN ~ CAST(-({n} + 1) AS UHUGEINT) ELSE {n}::UHUGEINT END"
                    )
                } else {
                    format!("TRY_CAST({n} AS UHUGEINT)")
                }
            }
            Self::String(_) | Self::FixedString(_) => {
                let text = if matches!(self, Self::FixedString(_)) {
                    format!("coalesce(nullif(rtrim({x},chr(0)),''),'0')")
                } else {
                    x.clone()
                };
                let pattern = if signed { "[+-]?[0-9]+" } else { "[+]?[0-9]+" };
                format!(
                    "CASE WHEN regexp_full_match({text},'{pattern}') THEN CAST({text} AS {target}) END"
                )
            }
        };
        let mut result = if matches!(mode, "OrDefault" | "OrZero") {
            format!("coalesce({converted},0::{target})")
        } else {
            converted
        };
        if nullable && !matches!(mode, "OrDefault") {
            result = format!("CASE WHEN {x} IS NULL THEN NULL ELSE {result} END");
        }
        Some((closed(site, &result, log), signed, output.nullable))
    }
}
