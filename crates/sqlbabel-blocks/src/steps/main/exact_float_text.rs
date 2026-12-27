//! The text of a DOUBLE that every engine writes alike, which step proofs compare.

use crate::steps::models::FloatSpelling;

/// The text of the DOUBLE column `v` that every engine writes alike: `<m>p<e>` for the finite nonzero v = m·2^e, where e is 52 below the exponent of v's binade (−1074 for a subnormal), so m is the integer of at most 53 bits that pins v exactly; `0` or `-0`, `nan`, `inf` or `-inf` otherwise. Every branch computes over a finite nonzero stand-in, since an engine may compute branches it does not take.
pub fn exact_float_text(v: &str, spelling: &FloatSpelling) -> String {
    let FloatSpelling {
        nan,
        log2,
        integer,
        text,
    } = spelling;
    let finite = format!("abs({v}) > 0 AND abs({v}) <= 1.7976931348623157e308");
    let x = format!("CASE WHEN {finite} THEN {v} ELSE 1 END");
    let a = format!("abs({x})");
    let b0 = format!("floor({})", log2.replace("{a}", &a));
    let b = format!(
        "({b0} - CASE WHEN power(2, {b0}) > {a} THEN 1 ELSE 0 END + CASE WHEN power(2, {b0} + 1) <= {a} THEN 1 ELSE 0 END)"
    );
    let e = format!("(CASE WHEN {b} < -1022 THEN -1022 ELSE {b} END - 52)");
    format!(
        "CASE WHEN {v} IS NULL THEN NULL WHEN {nan}({v}) THEN 'nan' \
         WHEN {v} = 0 THEN CASE WHEN CAST({v} AS {text}) LIKE '-%' THEN '-0' ELSE '0' END \
         WHEN NOT ({finite}) THEN CASE WHEN {v} > 0 THEN 'inf' ELSE '-inf' END \
         ELSE CAST(CAST({x} / power(2, {e}) AS {integer}) AS {text}) || 'p' || CAST(CAST({e} AS {integer}) AS {text}) END"
    )
}
