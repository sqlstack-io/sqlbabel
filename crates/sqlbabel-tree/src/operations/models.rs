//! The operations. None can hold a query's own names, values or SQL, so a recipe cannot depend on them.

/// What an operation means. Every option that changes an answer is a typed field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Operation {
    /// The first operand divided by the second, exactly, then rounded.
    ExactDivide {
        /// The dividend's type.
        dividend: DecimalType,
        /// The divisor's type.
        divisor: DecimalType,
        /// The answer's type.
        result: DecimalType,
        /// How the last decimal is rounded.
        rounding: Rounding,
        /// What dividing by zero does.
        on_zero: OnZero,
    },
}

/// An exact decimal type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DecimalType {
    /// Digits in all.
    pub precision: u8,
    /// Digits after the point.
    pub scale: u8,
}

/// How a digit past the last one kept is rounded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rounding {
    /// Halves go away from zero.
    HalfAwayFromZero,
    /// Halves go to the even digit.
    HalfToEven,
    /// Digits past the last are dropped.
    TowardZero,
}

/// What dividing by zero does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OnZero {
    /// The query fails.
    Error,
    /// The answer is NULL.
    Null,
    /// The answer is zero.
    Zero,
}
