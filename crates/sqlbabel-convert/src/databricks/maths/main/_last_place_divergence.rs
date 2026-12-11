//! `last_place_divergence`: the divergence a floating-point function relies on whenever it converts.

use crate::databricks::maths::constants::LAST_PLACE_DIVERGENCES;

/// The divergence the floating-point function `name` relies on, a DOUBLE whose last digits may differ from Databricks's; `None` for any other function.
pub(crate) fn last_place_divergence(name: &str) -> Option<&'static str> {
    LAST_PLACE_DIVERGENCES
        .iter()
        .find(|(function, _)| *function == name)
        .map(|(_, divergence)| *divergence)
}
