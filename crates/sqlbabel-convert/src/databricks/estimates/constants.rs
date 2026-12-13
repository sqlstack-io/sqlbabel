//! The approximate aggregates' defaults and limits, which convert to exact values relying on estimate.

/// The aggregate whose estimate of a distinct count converts to the exact count, relying on estimate.
pub(crate) const APPROX_COUNT_DISTINCT_NAME: &str = "APPROX_COUNT_DISTINCT";
/// The aggregates whose estimate a rule of its own converts to the exact value, relying on estimate.
pub(crate) const ESTIMATED_AGGREGATES: &[&str] =
    &["APPROX_PERCENTILE", "PERCENTILE_APPROX", "APPROX_TOP_K"];
/// APPROX_PERCENTILE's accuracy when the call gives none.
pub(crate) const DEFAULT_PERCENTILE_ACCURACY: u32 = 10_000;
/// APPROX_TOP_K's k and maxItemsTracked when the call gives none.
pub(crate) const DEFAULT_TOP_K: (u32, u32) = (5, 10_000);
/// What APPROX_TOP_K raises where its sketch may return fewer than k items.
pub(crate) const TOP_K_CUTOFF_ERROR: &str = "top_k_cutoff: APPROX_TOP_K over more distinct items than its sketch keeps exactly, whose k-th count is too small for Databricks to return k items";
/// APPROX_COUNT_DISTINCT's relative standard deviation when the call gives none.
pub(crate) const DEFAULT_RELATIVE_SD: &str = "0.05";
/// HyperLogLog++'s standard error times the square root of its register count: a relativeSD needs `(HLL_DEVIATION_CONSTANT / relativeSD)^2` registers, addressed by `ceil(log2)` of that many bits.
pub(crate) const HLL_DEVIATION_CONSTANT: f64 = 1.106;
/// The fewest register-address bits Databricks's HyperLogLog++ sketch accepts; a larger relativeSD leaves fewer and is rejected.
pub(crate) const HLL_MIN_ADDRESS_BITS: f64 = 4.0;
