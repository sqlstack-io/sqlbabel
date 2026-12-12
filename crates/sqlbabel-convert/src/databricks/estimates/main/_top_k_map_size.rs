//! `top_k_map_size`: the slots of the frequent-items sketch APPROX_TOP_K tracks its items in.

/// The map size of APPROX_TOP_K's sketch for `tracked` maxItemsTracked: the power of two from 4/3 of it, which keeps 3/4 of its slots exactly.
pub(crate) fn top_k_map_size(tracked: u32) -> u64 {
    (u64::from(tracked) * 4).div_ceil(3).next_power_of_two()
}
