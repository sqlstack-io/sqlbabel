//! Reject coordinates outside the supported domain.

use crate::raises::main::raised::raised;
pub fn outside_shape_domain(geographic: bool) -> String {
    raised(if geographic {
        "Outside the supported geography domain"
    } else {
        "Outside the supported planar geometry domain"
    })
}
