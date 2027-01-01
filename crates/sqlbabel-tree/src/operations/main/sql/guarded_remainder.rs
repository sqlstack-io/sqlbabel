//! `guarded_remainder`: an exact remainder by a power of two, on a warehouse without C's `fmod`.

use crate::operations::main::sql::filled::filled;
use crate::operations::models::FloatDivisor;
use crate::writing::models::Piece;

/// The first exponent from which 2^52 times the divisor is not asked about. From there every quotient is exact without it.
const WITHOUT_LIMIT: i16 = 971;

/// The SQL, exact because a number over a power of two keeps every digit. A dividend smaller than the divisor is the answer itself, and dividing it could lose digits. One 2^52 times as large or more leaves zero, and dividing it could be too large. `None` for any other divisor, which has no short exact SQL.
pub fn guarded_remainder(divisor: FloatDivisor) -> Option<Vec<Piece>> {
    let FloatDivisor::PowerOfTwo(exponent) = divisor else {
        return None;
    };
    Some(filled(if exponent < WITHOUT_LIMIT {
        "CASE WHEN ABS(#) < ABS(@) THEN # WHEN ABS(#) >= ABS(@) * 4503599627370496 THEN # * 0 ELSE SIGN(#) * (ABS(#) - ABS(@) * TRUNC(ABS(#) / ABS(@))) END"
    } else {
        "CASE WHEN ABS(#) < ABS(@) THEN # ELSE SIGN(#) * (ABS(#) - ABS(@) * TRUNC(ABS(#) / ABS(@))) END"
    }))
}
