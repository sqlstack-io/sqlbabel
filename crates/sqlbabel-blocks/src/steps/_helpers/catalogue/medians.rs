//! The upper middle integer is the first discrete half-rank in descending order.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::{QUANTILE_CONT, QUANTILE_DISC};
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::{EXACT_MEDIAN_ID, INTERPOLATED_MEDIAN_ID, RESERVOIR_CAPACITY};
use crate::steps::models::{ArrayStep, ElementKind, ScalarOperand, TypedStep};

impl ScalarOperand {
    /// The two interpolation conventions agree at one half. ClickHouse subtracts in Int32 before widening.
    pub fn interpolated_median(
        self,
        (name, level): (&str, &str),
        sql: &str,
        (bounds, rows): (Option<(i128, i128)>, usize),
        log: &ProvenanceLog,
    ) -> Option<String> {
        if !matches!(level, "0.5") {
            return None;
        }
        let domain = match (name, self.kind) {
            (
                "median" | "quantile",
                ElementKind::Integer {
                    signed: false,
                    bits: 8,
                },
            ) if rows <= RESERVOIR_CAPACITY => "rows<=8192",
            ("quantileExactInclusive" | "quantileExactExclusive", kind) => match kind {
                ElementKind::Integer {
                    signed: true,
                    bits: 32,
                } => {
                    let (min, max) = bounds?;
                    if max.abs_diff(min) > i32::MAX as u128 {
                        return None;
                    }
                    "span<=2147483647"
                }
                ElementKind::Integer { bits: 8 | 16, .. }
                | ElementKind::Integer {
                    signed: false,
                    bits: 32,
                } => "full",
                _ => return None,
            },
            _ => return None,
        };
        let result = Self {
            kind: ElementKind::Float64,
            nullable: self.nullable,
        };
        let signature = format!(
            "Aggregate({name},0.5,{},{domain})->{}",
            self.family(),
            result.family()
        );
        let step = TypedStep {
            id: INTERPOLATED_MEDIAN_ID,
            block: QUANTILE_CONT,
        };
        let (site, marked) = step.open(vec![signature], &[sql], log);
        let value = format!("quantile_cont({}::DOUBLE,0.5)", marked[0]);
        let result = if self.nullable {
            value
        } else {
            format!("coalesce({value},'NaN'::DOUBLE)")
        };
        Some(closed(site, &result, log))
    }

    /// Resolve the exact variant and preserve both the input width and the empty-group result.
    pub fn exact_median(
        self,
        name: &str,
        level: &str,
        sql: &str,
        log: &ProvenanceLog,
    ) -> Option<String> {
        if !matches!(level, "0.5") || !matches!(self.kind, ElementKind::Integer { .. }) {
            return None;
        }
        let fraction = match name {
            "quantileExact" | "medianExact" | "quantileExactHigh" | "medianExactHigh" => "-0.5",
            "quantileExactLow" | "medianExactLow" => "0.5",
            _ => return None,
        };
        let Ok(array) = ArrayStep::resolve(&[self]) else {
            return None;
        };
        let target = array.target;
        let family = self.family();
        let signature = format!("Aggregate({name},0.5,{family})->{family}");
        let step = TypedStep {
            id: EXACT_MEDIAN_ID,
            block: QUANTILE_DISC,
        };
        let (site, marked) = step.open(vec![signature], &[sql], log);
        let value = format!("quantile_disc({}, {fraction})", marked[0]);
        let result = match self.nullable {
            true => value,
            false => format!("coalesce({value}, CAST(0 AS {target}))"),
        };
        Some(closed(site, &result, log))
    }
}
