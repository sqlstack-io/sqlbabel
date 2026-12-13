//! Fixed names verification reads.

/// The columns a percentile receipt names: the source's estimate, the exact discrete percentile, the values counted, and how many lie below and at or below the estimate, which bound its rank.
pub(crate) const PERCENTILE_RECEIPT: [&str; 5] = ["est", "exact", "n", "below", "at_or_below"];
/// The columns a top-k receipt names, one row per returned item: the item, its estimated count, its exact count and the rows counted.
pub(crate) const TOP_K_RECEIPT: [&str; 4] = ["item", "approx_count", "exact_count", "n"];
