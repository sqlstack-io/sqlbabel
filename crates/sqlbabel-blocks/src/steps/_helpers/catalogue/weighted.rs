//! Bounded, whole-group statistics on byte observations and explicit UInt32 keys.

use std::collections::HashSet;

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::INTEGER_REDUCTION;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::{
    EXACT_RANK_CAPACITY, RESERVOIR_CAPACITY, TIMING_CAPACITY, WEIGHTED_REDUCTION_ID,
};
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
    /// Each gap between adjacent endpoints belongs to the union if any span covers it.
    pub fn interval_length(
        columns: &[(&str, Self, &[i128])],
        rows: usize,
        log: &ProvenanceLog,
    ) -> Option<String> {
        let [(x, ty, _), (y, KEY, _)] = columns else {
            return None;
        };
        if ty.kind != KEY.kind || rows > EXACT_RANK_CAPACITY {
            return None;
        }
        let step = TypedStep {
            id: WEIGHTED_REDUCTION_ID,
            block: INTEGER_REDUCTION,
        };
        let signature = format!("intervalLengthSum({},rows<=49)->UInt64", ty.family());
        let (site, args) = step.open(vec![signature, KEY.family()], &[x, y], log);
        let (x, y) = (&args[0], &args[1]);
        let spans =
            format!("list([least({x},{y}),greatest({x},{y})]) FILTER (WHERE {x} IS NOT NULL)");
        let covered = "list_bool_or(list_transform(spans,lambda s: s[1]<=ends[i] AND hi<=s[2]))";
        let lengths = format!(
            "list_transform(ends[2:],lambda hi,i: CASE WHEN {covered} THEN hi-ends[i] ELSE 0 END)"
        );
        let total = format!(
            "list_transform([list_sort(list_distinct(flatten(spans)))],lambda ends: list_sum({lengths}))[1]"
        );
        let value =
            format!("coalesce(list_transform([{spans}],lambda spans: {total})[1],0)::UBIGINT");
        Some(closed(site, &value, log))
    }

    /// Small uncompressed summaries select the lower middle; GK quartiles always return a non-null array.
    pub fn small_rank(
        (name, levels): (&str, &[&str]),
        columns: &[(&str, Self, &[i128])],
        rows: usize,
        log: &ProvenanceLog,
    ) -> Option<(String, Self, bool)> {
        let [(x, ty, _)] = columns else {
            return None;
        };
        if ty.kind != BYTE || rows > EXACT_RANK_CAPACITY {
            return None;
        }
        let (kind, array, empty) = match (name, levels) {
            ("groupArraySorted", [limit]) => {
                let Ok(n) = limit.parse::<usize>() else {
                    return None;
                };
                if !(1..=EXACT_RANK_CAPACITY).contains(&n) || n.to_string() != *limit {
                    return None;
                }
                (BYTE, true, "[]::UTINYINT[]")
            }
            ("quantileGK" | "medianGK", ["100", "0.5"]) => (BYTE, false, "0::UTINYINT"),
            ("quantilesGK", ["100", "0.25", "0.75"]) => (BYTE, true, "[0,0]::UTINYINT[]"),
            ("quantileTDigest" | "medianTDigest", ["0.5"]) => {
                (ElementKind::Float32, false, "'NaN'::FLOAT")
            }
            _ => return None,
        };
        let output = Self {
            kind,
            nullable: ty.nullable && !array,
        };
        let result = if array {
            format!("Array({})", output.family())
        } else {
            output.family()
        };
        let signature = format!(
            "{name}({},{},rows<=49)->{result}",
            ty.family(),
            levels.join(",")
        );
        let step = TypedStep {
            id: WEIGHTED_REDUCTION_ID,
            block: INTEGER_REDUCTION,
        };
        let (site, marked) = step.open(vec![signature], &[x], log);
        let x = &marked[0];
        let rank = if let ("groupArraySorted", [limit]) = (name, levels) {
            format!("(list({x} ORDER BY {x}) FILTER (WHERE {x} IS NOT NULL))[:{limit}]")
        } else if array {
            format!("quantile_disc({x},[0.25,0.75])")
        } else if kind == BYTE {
            format!("quantile_disc({x},0.5)")
        } else {
            format!("quantile_disc({x},0.5)::FLOAT")
        };
        let sql = if output.nullable {
            rank
        } else {
            format!("coalesce({rank},{empty})")
        };
        Some((closed(site, &sql, log), output, array))
    }

    /// Retain a NULL outer tuple when no eligible observation exists, not a pair of NULL fields.
    pub fn extreme_pair(
        name: &str,
        columns: &[(&str, Self, &[i128])],
        log: &ProvenanceLog,
    ) -> Option<String> {
        let [(x, ty, _), (key, KEY, keys)] = columns else {
            return None;
        };
        let operation = match name {
            "argAndMin" => "arg_min",
            "argAndMax" => "arg_max",
            _ => return None,
        };
        if ty.kind != BYTE || keys.iter().collect::<HashSet<_>>().len() != keys.len() {
            return None;
        }
        let result = if ty.nullable {
            "Nullable(Tuple(UInt8,UInt32))"
        } else {
            "Tuple(UInt8,UInt32)"
        };
        let families = vec![
            format!("{name}({},distinct_order)->{result}", ty.family()),
            KEY.family(),
        ];
        let step = TypedStep {
            id: WEIGHTED_REDUCTION_ID,
            block: INTEGER_REDUCTION,
        };
        let (site, marked) = step.open(families, &[x, key], log);
        let x = &marked[0];
        let k = &marked[1];
        let pair = format!("{operation}(row({x},{k}),{k}) FILTER (WHERE {x} IS NOT NULL)");
        let sql = if ty.nullable {
            pair
        } else {
            format!("coalesce({pair},row(0::UTINYINT,0::UINTEGER))")
        };
        Some(closed(site, &sql, log))
    }

    /// Padding both endpoints converts the inclusive rank to the exclusive rank, clamped at either end.
    pub fn quartiles(
        (name, levels): (&str, &[&str]),
        columns: &[(&str, Self, &[i128])],
        rows: usize,
        log: &ProvenanceLog,
    ) -> Option<(String, ElementKind)> {
        let (x, ty, _) = *columns.first()?;
        if ty.kind != BYTE || !matches!(levels, ["0.25", "0.75"]) {
            return None;
        }
        let mut args = vec![x];
        let (domain, kind) = match (name, columns) {
            ("quantiles", [_]) if rows <= RESERVOIR_CAPACITY => {
                ("rows<=8192", ElementKind::Float64)
            }
            ("quantilesExactInclusive" | "quantilesExactExclusive", [_]) => {
                ("full", ElementKind::Float64)
            }
            ("quantilesTimingWeighted", [_, (key, KEY, weights)])
                if weights.len() == rows && positive_weights(weights) =>
            {
                args.push(*key);
                ("positive_weights;sum<=30", ElementKind::Float32)
            }
            _ => return None,
        };
        let element = Self {
            kind,
            nullable: false,
        };
        let mut families = vec![format!(
            "{name}({},0.25,0.75,{domain})->Array({})",
            ty.family(),
            element.family()
        )];
        if args.len() > 1 {
            families.push(KEY.family());
        }
        let step = TypedStep {
            id: WEIGHTED_REDUCTION_ID,
            block: INTEGER_REDUCTION,
        };
        let (site, marked) = step.open(families, &args, log);
        let x = &marked[0];
        let sql = match name {
            "quantilesTimingWeighted" => format!(
                "list_aggregate(flatten(list(repeat([{x}],{}::BIGINT)) FILTER (WHERE {x} IS NOT NULL)),'quantile_disc',[-0.75,-0.25])::FLOAT[]",
                marked[1]
            ),
            "quantilesExactExclusive" => format!(
                "list_aggregate(list_concat([min({x})],list({x}),[max({x})])::DOUBLE[],'quantile_cont',[0.25,0.75])"
            ),
            _ => format!("quantile_cont({x}::DOUBLE,[0.25,0.75])"),
        };
        let target = if kind == ElementKind::Float32 {
            "FLOAT"
        } else {
            "DOUBLE"
        };
        let sql =
            format!("CASE WHEN count({x})=0 THEN ['NaN'::{target},'NaN'::{target}] ELSE {sql} END");
        Some((closed(site, &sql, log), kind))
    }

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
            (_, _, Some(weights)) if positive_weights(weights) => {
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

fn positive_weights(weights: &[i128]) -> bool {
    let total = weights.iter().try_fold(
        0_i128,
        |sum, &w| {
            if w > 0 { sum.checked_add(w) } else { None }
        },
    );
    total.is_some_and(|sum| sum > 0 && sum < TIMING_CAPACITY as i128)
}
