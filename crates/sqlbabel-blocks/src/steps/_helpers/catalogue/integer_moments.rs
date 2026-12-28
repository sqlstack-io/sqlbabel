//! Non-stable statistics use raw sums, then ClickHouse's order of floating-point operations.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::INTEGER_REDUCTION;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::INTEGER_MOMENTS_ID;
use crate::steps::models::{ElementKind, ScalarOperand, TypedStep};

type Column<'a> = (&'a str, ScalarOperand, &'a [i128]);

const EXACT: u128 = 1_u128 << 53;

/// All other squares sum exactly and leave the largest unchanged, even with fused multiplication.
fn dominant_square((_, ty, values): &Column<'_>) -> Option<()> {
    if !matches!(
        ty.kind,
        ElementKind::Integer {
            signed: false,
            bits: 32
        }
    ) {
        return None;
    }
    let mut sum = 0_u128;
    let mut largest = 0_u128;
    let mut squares = 0_u128;
    for &value in *values {
        let Ok(x) = u32::try_from(value) else {
            return None;
        };
        let x = u128::from(x);
        sum = sum.checked_add(x)?;
        largest = largest.max(x * x);
        squares = squares.checked_add(x * x)?;
    }
    let rest = squares - largest;
    let rounded = largest as f64;
    (sum <= EXACT
        && rest <= EXACT
        && (squares as f64).to_bits() == rounded.to_bits()
        && (rounded + rest as f64).to_bits() == rounded.to_bits())
    .then_some(())
}

/// Bound every partial sum, even if filtering discards values that would have cancelled.
fn magnitude((_, ty, values): &Column<'_>, rows: usize) -> Option<u128> {
    let ElementKind::Integer {
        bits: 8 | 16 | 32 | 64,
        ..
    } = ty.kind
    else {
        return None;
    };
    let largest = values.iter().map(|x| x.unsigned_abs()).max()?;
    (rows as u128).checked_mul(largest.max(1))
}

impl ScalarOperand {
    /// Use the same complete rows for all terms. Every permitted merge tree gives the same sums.
    pub fn integer_moments(
        name: &str,
        columns: &[Column<'_>],
        rows: usize,
        log: &ProvenanceLog,
    ) -> Option<(String, bool)> {
        let operation = match (name, columns.len()) {
            ("sumKahan", 1) => "sumKahan",
            ("varPop" | "VAR_POP", 1) => "varPop",
            ("varSamp" | "VAR_SAMP", 1) => "varSamp",
            ("stddevPop" | "STDDEV_POP" | "STD", 1) => "stddevPop",
            ("stddevSamp" | "STDDEV_SAMP", 1) => "stddevSamp",
            ("covarPop" | "COVAR_POP", 2) => "covarPop",
            ("covarSamp" | "COVAR_SAMP", 2) => "covarSamp",
            ("corr", 2) => "corr",
            _ => return None,
        };
        if rows == 0 {
            return None;
        }
        let domain = if matches!(operation, "sumKahan") {
            let total = columns[0]
                .2
                .iter()
                .try_fold(0_u128, |sum, x| sum.checked_add(x.unsigned_abs()))?;
            if total > EXACT {
                return None;
            }
            "abs_sum<=2^53"
        } else {
            let left = magnitude(columns.first()?, rows)?;
            let right = magnitude(columns.last()?, rows)?;
            let product = left.checked_mul(right)?;
            if product <= EXACT
                && (!matches!(operation, "corr") || product.checked_mul(product)? <= EXACT)
            {
                "exact53"
            } else if let [column] = columns {
                dominant_square(column)?;
                "dominant_square"
            } else {
                return None;
            }
        };
        let nullable = columns.iter().any(|(_, ty, ..)| ty.nullable);
        let result = Self {
            kind: ElementKind::Float64,
            nullable,
        };
        let mut families: Vec<_> = columns.iter().map(|(_, ty, ..)| ty.family()).collect();
        families[0] = format!("{operation}({},{domain})->{}", families[0], result.family());
        let args: Vec<_> = columns.iter().map(|(sql, ..)| *sql).collect();
        let step = TypedStep {
            id: INTEGER_MOMENTS_ID,
            block: INTEGER_REDUCTION,
        };
        let (site, marked) = step.open(families, &args, log);
        let x = format!("{}::DOUBLE", marked[0]);
        if matches!(operation, "sumKahan") {
            let sum = format!("sum({x})");
            let sql = if nullable {
                sum
            } else {
                format!("coalesce({sum},0::DOUBLE)")
            };
            return Some((closed(site, &sql, log), nullable));
        }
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
