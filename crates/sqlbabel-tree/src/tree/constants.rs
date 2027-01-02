//! The numbers a tree is read with: the largest decimal constant every warehouse can hold, 2, and the parts of a 64-bit floating-point number.

/// Digits in all.
pub(crate) const MAX_DIGITS: usize = 38;
/// Digits after the point.
pub(crate) const MAX_SCALE: u8 = 37;
/// The power that is one multiply on some warehouses.
pub(crate) const TWO: i128 = 2;
/// The bits of a 64-bit floating-point number after its exponent.
pub(crate) const FRACTION_BITS: u32 = 52;
/// What is taken off a stored exponent.
pub(crate) const EXPONENT_BIAS: i16 = 1023;
/// The exponent of the smallest number above zero.
pub(crate) const LEAST_EXPONENT: i16 = -1074;
