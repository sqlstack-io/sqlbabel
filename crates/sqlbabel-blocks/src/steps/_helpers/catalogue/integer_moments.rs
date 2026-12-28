//! Non-stable statistics use raw sums, then ClickHouse's order of floating-point operations.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::INTEGER_REDUCTION;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::INTEGER_MOMENTS_ID;
use crate::steps::models::{ElementKind, ScalarOperand, TypedStep};

type Column<'a> = (&'a str, ScalarOperand, Option<(i128, i128)>);

/// Bound every partial sum, even if filtering discards values that would have cancelled.
fn magnitude((_, ty, bounds): &Column<'_>, rows: usize) -> Option<u128> {
    let ElementKind::Integer {
        bits: 8 | 16 | 32 | 64,
        ..
    } = ty.kind
    else {
        return None;
    };
    let (lo, hi) = (*bounds)?;
    (rows as u128).checked_mul(lo.unsigned_abs().max(hi.unsigned_abs()).max(1))
}

impl ScalarOperand {
    /// Use the same complete rows for all terms. Each sum and product must be exact before division.
    pub fn integer_moments(
        name: &str,
        columns: &[Column<'_>],
        rows: usize,
        log: &ProvenanceLog,
    ) -> Option<(String, bool)> {
        let operation = match (name, columns.len()) {
            ("varPop" | "VAR_POP", 1) => "varPop",
            ("varSamp" | "VAR_SAMP", 1) => "varSamp",
            ("stddevPop" | "STDDEV_POP" | "STD", 1) => "stddevPop",
            ("stddevSamp" | "STDDEV_SAMP", 1) => "stddevSamp",
            ("covarPop" | "COVAR_POP", 2) => "covarPop",
            ("covarSamp" | "COVAR_SAMP", 2) => "covarSamp",
            ("corr", 2) => "corr",
            _ => return None,
        };
        let left = magnitude(columns.first()?, rows)?;
        let right = magnitude(columns.last()?, rows)?;
        let product = left.checked_mul(right)?;
        let limit = 1_u128 << 53;
        if rows == 0
            || product > limit
            || (matches!(operation, "corr") && product.checked_mul(product)? > limit)
        {
            return None;
        }
        let nullable = columns.iter().any(|(_, ty, _)| ty.nullable);
        let result = Self {
            kind: ElementKind::Float64,
            nullable,
        };
        let mut families: Vec<_> = columns.iter().map(|(_, ty, _)| ty.family()).collect();
        families[0] = format!("{operation}({},exact53)->{}", families[0], result.family());
        let args: Vec<_> = columns.iter().map(|(sql, _, _)| *sql).collect();
        let step = TypedStep {
            id: INTEGER_MOMENTS_ID,
            block: INTEGER_REDUCTION,
        };
        let (site, marked) = step.open(families, &args, log);
        let x = format!("{}::DOUBLE", marked[0]);
        let y = marked
            .get(1)
            .map_or_else(|| x.clone(), |y| format!("{y}::DOUBLE"));
        let filter = format!("FILTER (WHERE {x} IS NOT NULL AND {y} IS NOT NULL)");
        let n = format!("(count(*) {filter})::DOUBLE");
        let sum = |v: &str| format!("(sum({v}) {filter})");
        let sx = sum(&x);
        let sy = sum(&y);
        let xy = sum(&format!("{x}*{y}"));
        let sample = operation.ends_with("Samp");
        let denominator = if sample {
            format!("({n}-1)")
        } else {
            n.clone()
        };
        let raw = format!("(({xy}-{sx}*{sy}/{n})/{denominator})");
        let value = match operation {
            "corr" => {
                let xx = sum(&format!("{x}*{x}"));
                let yy = sum(&format!("{y}*{y}"));
                format!("({n}*{xy}-{sx}*{sy})/sqrt(({n}*{xx}-{sx}*{sx})*({n}*{yy}-{sy}*{sy}))")
            }
            "varPop" | "varSamp" => format!("greatest(0::DOUBLE,{raw})"),
            "stddevPop" | "stddevSamp" => format!("sqrt(greatest(0::DOUBLE,{raw}))"),
            _ => raw,
        };
        let empty = if nullable { "NULL" } else { "'NaN'::DOUBLE" };
        let singleton = if sample {
            format!("WHEN {n}=1 THEN 'NaN'::DOUBLE")
        } else {
            String::new()
        };
        let sql = format!("CASE WHEN {n}=0 THEN {empty} {singleton} ELSE {value} END");
        Some((closed(site, &sql, log), nullable))
    }
}
