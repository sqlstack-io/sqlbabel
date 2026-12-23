//! Relation, distance or azimuth between two decoded shapes, already in argument order.

use crate::spatial_relations::_helpers::formulas::{planar, spherical};

/// `ST_WITHIN` and `ST_COVEREDBY` callers pass their arguments swapped.
pub fn relation(name: &str, left: &str, right: &str, on_sphere: bool) -> String {
    if on_sphere {
        spherical(name, left, right)
    } else {
        planar(name, left, right)
    }
}
