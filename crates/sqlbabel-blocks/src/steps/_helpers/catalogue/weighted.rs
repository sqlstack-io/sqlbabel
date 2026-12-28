//! Bounded, whole-group statistics on byte observations and explicit UInt32 keys.

use std::collections::HashSet;

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::INTEGER_REDUCTION;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::{RESERVOIR_CAPACITY, TIMING_CAPACITY, WEIGHTED_REDUCTION_ID};
use crate::steps::models::{ElementKind, ScalarOperand, TypedStep};

const BYTE: ElementKind = ElementKind::Integer {
    signed: false,
    bits: 8,
};
const KEY: ScalarOperand = ScalarOperand {
    kind: ElementKind::Integer {
        signed: false,
        bits: 32,
    },
    nullable: false,
};

impl ScalarOperand {
    /// Positive weights preserve the distinction between no observations and zero effective mass.
    pub fn weighted_reduction(
        (name, level): (&str, Option<&str>),
        columns: &[(&str, Self, &[i128])],
        rows: usize,
        log: &ProvenanceLog,
    ) -> Option<(String, Self)> {
        let (sql, observation, _) = *columns.first()?;
        if observation.kind != BYTE || rows == 0 {
            return None;
        }
        let mut args = vec![sql];
        let keys = match columns {
            [_] => None,
            [_, (key, KEY, values)] if values.len() == rows => {
                args.push(*key);
                Some(*values)
            }
            _ => return None,
        };
        let (domain, kind) = match (name, level, keys) {
            ("argMin" | "argMax", None, Some(values))
                if values.iter().collect::<HashSet<_>>().len() == rows =>
            {
                ("distinct_order", BYTE)
            }
            ("medianDeterministic" | "quantileDeterministic", Some("0.5"), Some(_))
                if rows <= RESERVOIR_CAPACITY =>
            {
                ("determinator;0.5;rows<=8192", ElementKind::Float64)
            }
            ("medianTiming" | "quantileTiming", Some("0.5"), None) if rows <= TIMING_CAPACITY => {
                ("timing;0.5;rows<=31", ElementKind::Float32)
            }
            (_, _, Some(weights)) => {
                let total = weights.iter().try_fold(0_i128, |sum, &w| {
                    if w > 0 { sum.checked_add(w) } else { None }
                })?;
                if total >= TIMING_CAPACITY as i128 {
                    return None;
                }
                let kind = match (name, level) {
                    ("avgWeighted", None) => ElementKind::Float64,
                    ("medianExactWeighted" | "quantileExactWeighted", Some("0.5")) => BYTE,
                    (
                        "medianExactWeightedInterpolated" | "quantileExactWeightedInterpolated",
                        Some("0.5"),
                    ) => ElementKind::Float64,
                    ("medianTimingWeighted" | "quantileTimingWeighted", Some("0.5")) => {
                        ElementKind::Float32
                    }
                    _ => return None,
                };
                (
                    if level.is_some() {
                        "positive_weights;0.5;sum<=30"
                    } else {
                        "positive_weights;sum<=30"
                    },
                    kind,
                )
            }
            _ => return None,
        };
        let output = Self {
            kind,
            nullable: observation.nullable,
        };
        let mut families = vec![format!(
            "{name}({},{domain})->{}",
            observation.family(),
            output.family()
        )];
        if keys.is_some() {
            families.push(KEY.family());
        }
        let step = TypedStep {
            id: WEIGHTED_REDUCTION_ID,
            block: INTEGER_REDUCTION,
        };
        let (site, marked) = step.open(families, &args, log);
        let x = &marked[0];
        let value = match name {
            "argMin" => format!("arg_min({x},{})", marked[1]),
            "argMax" => format!("arg_max({x},{})", marked[1]),
            "medianDeterministic" | "quantileDeterministic" => format!(
                "quantile_cont({x}::DOUBLE,0.5) FILTER (WHERE {} IS NOT NULL)",
                marked[1]
            ),
            "medianTiming" | "quantileTiming" => format!("quantile_disc({x},-0.5)::FLOAT"),
            _ => {
                let repeated = format!(
                    "flatten(list(repeat([{x}],{}::BIGINT)) FILTER (WHERE {x} IS NOT NULL))",
                    marked[1]
                );
                match kind {
                    BYTE => format!("list_aggregate({repeated},'quantile_disc',0.5)"),
                    ElementKind::Float32 => {
                        format!("list_aggregate({repeated},'quantile_disc',-0.5)::FLOAT")
                    }
                    _ if level.is_none() => format!("list_avg({repeated})"),
                    _ => format!("list_median({repeated})"),
                }
            }
        };
        let empty = match kind {
            BYTE => "0::UTINYINT",
            ElementKind::Float32 => "'NaN'::FLOAT",
            _ => "'NaN'::DOUBLE",
        };
        let sql = if observation.nullable {
            value
        } else {
            format!("coalesce({value},{empty})")
        };
        Some((closed(site, &sql, log), output))
    }
}
