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
        /// How many decimals the answer keeps.
        result: DivideResult,
        /// How the last decimal is rounded.
        rounding: Rounding,
        /// What dividing by zero does.
        on_zero: OnZero,
    },
    /// Two decimals added, subtracted or multiplied, exactly, then rounded once to the result's decimals, halves away from zero. A side of an add or subtract, or an answer, with more digits before the point than the result holds may fail or be exact.
    Arithmetic {
        /// Which of the three.
        operator: Operator,
        /// The first operand's type.
        left: DecimalType,
        /// The second operand's type.
        right: DecimalType,
        /// The answer's type.
        result: DecimalType,
        /// What happens on the way to the answer.
        steps: Steps,
    },
    /// A decimal of this type with the other sign.
    Negate(DecimalType),
}

/// What `Arithmetic` does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Operator {
    /// The first plus the second.
    Add,
    /// The first less the second.
    Subtract,
    /// The first times the second.
    Multiply,
}

/// How `Arithmetic` gets to its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Steps {
    /// Every step is exact.
    Exact,
    /// In signed 128-bit whole numbers of last decimals, as ClickHouse does. Writing a side of an add or subtract with the result's decimals wraps round without an error, then adding or subtracting them fails when it does not fit. A product wraps round without an error.
    Signed128,
}

/// An exact decimal type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DecimalType {
    /// Digits in all.
    pub precision: u8,
    /// Digits after the point.
    pub scale: u8,
}

/// How many decimals a divide's answer keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DivideResult {
    /// As many as this type.
    Fixed(DecimalType),
    /// As many as PostgreSQL's `numeric` divide works out from each pair of values: `max(16 - 4 * w, dividend scale, divisor scale, 0)`, at most 1000. Both values are written in base 10000. `w` is the place of the dividend's first digit less that of the divisor's, less one more when the dividend's first digit is not the larger. The answer is not a decimal of any one type.
    NumericQuotientScale,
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
    /// The query fails, unless the dividend is NULL: that answer is NULL.
    Error,
    /// The query fails, even when the dividend is NULL.
    ErrorEvenIfDividendNull,
    /// The answer is NULL.
    Null,
    /// The answer is zero.
    Zero,
}
