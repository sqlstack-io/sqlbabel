//! `loses_zero_sign`: whether BigQuery can give a zero answer the other sign.

use crate::tree::_helpers::zero_signs::zero_signs;
use crate::tree::models::Node;

/// Whether `node` can give both 0 and -0 on BigQuery. Where a stored column repeats its values, BigQuery can then give all of those zeros one sign.
#[must_use]
pub fn loses_zero_sign(node: &Node) -> bool {
    let signs = zero_signs(node);
    signs.plus && signs.minus
}
