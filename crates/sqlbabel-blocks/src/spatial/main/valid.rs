//! H3 cell validation without a spatial extension.

use crate::spatial::constants::{LEVEL, PENTAGON_BASE};

/// Unused octal digits must be 7 and pentagons lack a first nonzero digit of 1.
pub fn valid() -> String {
    format!(
        "(c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,{LEVEL}),'7') \
        AND substr(d,{LEVEL}+1) = repeat('7',15-{LEVEL}) \
        AND NOT ({PENTAGON_BASE} AND regexp_matches(d,'^0*1'))"
    )
}
