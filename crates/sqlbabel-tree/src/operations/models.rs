//! The operations. None can hold a query's own names, values or SQL, so a recipe cannot depend on them.

use crate::operations::types::{CastSide, StoredType};

/// What an operation means. Every option that changes an answer is a typed field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Operation {
    /// A random number that one warehouse's own function works out from a seed, a written 64-bit whole number. No other function gives the same one, so only that function can stand for it, and it is never part of another operation.
    SeededRandom(SeededFunction),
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
    /// A decimal with the other sign.
    Negate {
        /// Its type.
        value: DecimalType,
        /// What it does to a calculated number past the type, at the smallest one that 32, 64, 128 or 256 bits hold. No column holds that number.
        past: PastType,
    },
    /// A decimal without its sign. The result holds the answer for every number its type holds.
    Absolute {
        /// Its type.
        value: DecimalType,
        /// The answer's type.
        result: DecimalType,
        /// The same as for a minus sign.
        past: PastType,
    },
    /// A decimal rounded once to a written number of digits. An answer with more digits before the point than the result holds may fail or be exact.
    Round {
        /// Its type.
        value: DecimalType,
        /// The digits kept after the point, or below zero, how many before it become zeros.
        digits: i8,
        /// How the last digit kept is rounded.
        rounding: Rounding,
        /// The answer's type.
        result: DecimalType,
        /// What an answer past 38 digits does.
        past: PastRounding,
    },
    /// PostgreSQL's quotient of two decimals, whose decimals the values decide, rounded a second time to a written number of digits. Its operand is that divide. The two roundings together can give another answer than one: a quotient just below a half may be rounded up to the half first.
    RoundQuotient {
        /// The digits kept after the point, or below zero how many before it become zeros.
        digits: i8,
        /// How the last digit kept is rounded.
        rounding: Rounding,
        /// A type that holds every answer.
        result: DecimalType,
    },
    /// Two whole numbers added, subtracted or multiplied, exactly.
    WholeArithmetic {
        /// Which of the three.
        operator: Operator,
        /// The first operand's type.
        left: WholeType,
        /// The second operand's type.
        right: WholeType,
        /// The answer's type.
        result: WholeType,
        /// What an answer outside that type does.
        past: PastType,
    },
    /// A whole number with the other sign.
    WholeNegate {
        /// Its type.
        value: WholeType,
        /// The answer's type.
        result: WholeType,
        /// What an answer outside that type does.
        past: PastType,
    },
    /// A whole number without its sign. An answer outside the result's type fails.
    WholeAbsolute {
        /// Its type.
        value: WholeType,
        /// The answer's type.
        result: WholeType,
    },
    /// A written base to the power of a whole number. It is 0 below zero, and the largest number of the result's type where the power does not fit that.
    WholePower {
        /// The base, 2 or 10.
        base: u8,
        /// The type of the number it is raised to.
        value: WholeType,
        /// The answer's type.
        result: WholeType,
    },
    /// How many bits are 1 in a whole number written in `counted` bits. One below zero is written as 2 to that power more than it is, so -1 has `counted` of them. Only the lowest bits are counted of one that needs more. The result holds every answer.
    CountBits {
        /// Its type.
        value: WholeType,
        /// The bits it is written in, at most 256.
        counted: u16,
        /// The answer's type.
        result: WholeType,
    },
    /// A whole number as text, in the digits of another base, then the letters from A. Zero is `0`, and there are no other zeros in front unless `whole_groups_of` asks for them.
    WholeDigits {
        /// Its type.
        value: WholeType,
        /// The base, from 2 to 36.
        base: u8,
        /// What a number below zero gives.
        below_zero: DigitsBelowZero,
        /// The size of the letters.
        letters: Letters,
        /// Zeros are added in front until the number of digits is a multiple of this. 1 adds none.
        whole_groups_of: u8,
    },
    /// An exact number without decimals in a whole-number type, as a cast gives it. A reader rounds one with decimals first.
    ToWhole {
        /// Its type.
        value: NumberType,
        /// The answer's type.
        result: WholeType,
        /// What a number outside that type does.
        past: PastType,
        /// What NULL does.
        null: CastNull,
    },
    /// A whole number that must fit this type. The query fails where it does not. NULL stays NULL. Only writers use it, on a warehouse that calculates in a wider type than the source.
    WholeWithin(WholeType),
    /// The same for a decimal.
    DecimalWithin {
        /// Its type.
        kind: DecimalType,
        /// Where that type ends.
        end: DecimalEnd,
    },
    /// A whole number, or another one in its place where it is the one named. NULL stays NULL.
    WholeReplace {
        /// Its type and the answer's.
        value: WholeType,
        /// The number that is replaced.
        replaced: i128,
        /// What takes its place.
        with: i128,
    },
    /// The greatest number that divides two whole numbers, or the lowest one that both divide. It is exact and never below zero. Beside 0, the greatest divisor is the other number without its sign, and the lowest multiple is 0.
    Common {
        /// Which of the two.
        of: CommonOf,
        /// The first one's type.
        left: WholeType,
        /// The second one's type.
        right: WholeType,
        /// The answer's type.
        result: WholeType,
        /// What an answer outside that type does.
        past: PastType,
        /// Which numbers fail although they have an answer.
        fails: CommonFails,
    },
    /// A whole number rounded once to a written number of digits.
    WholeRound {
        /// Its type.
        value: WholeType,
        /// Below zero, how many digits before the point become zeros. Otherwise nothing changes but the type.
        digits: i8,
        /// How the last digit kept is rounded.
        rounding: Rounding,
        /// The answer's type.
        result: WholeType,
        /// What an answer outside that type does.
        past: PastRounding,
    },
    /// The first exact number divided by the second, and the quotient cut toward zero to a whole number. It is never rounded on the way. An answer outside the result's type fails.
    WholeDivide {
        /// The dividend's type.
        dividend: NumberType,
        /// The divisor's type.
        divisor: NumberType,
        /// The answer's type. A decimal one has no decimals.
        result: NumberType,
        /// What dividing by zero does.
        on_zero: OnZero,
    },
    /// What is left of the first exact number once the second is taken away from it a whole number of times. It is exact, and does not fail when that number of times is too large for a type. The result holds every answer.
    Remainder {
        /// The dividend's type.
        dividend: NumberType,
        /// The divisor's type.
        divisor: NumberType,
        /// The answer's type.
        result: NumberType,
        /// The sign of an answer other than zero.
        sign: RemainderSign,
        /// What dividing by zero does.
        on_zero: OnZero,
        /// Which numbers fail although they have an answer.
        fails: RemainderFails,
    },
    /// A whole number as an exact decimal, which is how it is used beside one. The type may have fewer digits than the largest values, which may then fail or be exact.
    WholeToDecimal {
        /// Its type.
        value: WholeType,
        /// The decimal it becomes.
        result: DecimalType,
    },
    /// An exact number in a decimal type that holds every value of its own, as a cast gives it. It changes no number. A reader rounds one with more decimals first.
    ToDecimal {
        /// Its type.
        value: NumberType,
        /// The answer's type.
        result: DecimalType,
        /// What NULL does.
        null: CastNull,
    },
    /// Two floating-point numbers of one width added, subtracted or multiplied, and rounded once to that width, as IEEE 754 says.
    FloatArithmetic {
        /// Which of the three.
        operator: Operator,
        /// The width of both operands and of the answer.
        width: FloatWidth,
        /// What an answer the width cannot hold does.
        past: PastFloat,
    },
    /// The first floating-point number divided by the second, and rounded once, as IEEE 754 says.
    FloatDivide {
        /// The width of both operands and of the answer.
        width: FloatWidth,
        /// What dividing by zero does.
        on_zero: FloatOnZero,
        /// What an answer the width cannot hold does.
        past: PastFloat,
    },
    /// What is left of the first floating-point number once the second is taken away from it a whole number of times. NULL on either side gives NULL.
    FloatRemainder {
        /// How it is worked out.
        rule: FloatRemainderRule,
        /// What dividing by zero does. `InfinityOrNan` always gives NaN here.
        on_zero: FloatOnZero,
    },
    /// A floating-point number of this width with the other sign. Zero and NaN have one too, but NaN's is not kept.
    FloatNegate(FloatWidth),
    /// A floating-point number of this width without its sign: -0 becomes 0. NaN stays NaN.
    FloatAbsolute(FloatWidth),
    /// -1 for a number below zero, 0 for zero and 1 for one above. NaN gives what `value` says.
    Sign {
        /// What the number is.
        value: SignOf,
        /// The answer's type.
        result: SignType,
    },
    /// The same for a floating-point number, as a 64-bit one, but NaN stays NaN.
    FloatSign {
        /// The operand's width.
        width: FloatWidth,
        /// What -0 gives.
        zero: ZeroSign,
    },
    /// The square root of a 64-bit floating-point number, rounded to the nearest one. The root of -0 is -0.
    SquareRoot(BelowZero),
    /// The square root of a decimal, as a decimal.
    DecimalRoot {
        /// Its type.
        value: DecimalType,
        /// Which digits the answer keeps.
        digits: RootDigits,
        /// What a number below zero gives.
        below_zero: BelowZero,
    },
    /// A decimal to a power from 2 to 4, as PostgreSQL gives it: the exact power, rounded half away from zero to 16 decimals less the digits before its point, and never to fewer decimals than the value has.
    DecimalPower {
        /// The type of the value.
        value: DecimalType,
        /// The power.
        exponent: u8,
    },
    /// The first 64-bit floating-point number to the power of the second. No warehouse promises the last digits, so the answer is only near the exact one, as `measured_max_ulps` says. Where the rules say nothing, C's `pow` does: anything to the power of 0 is 1, and a zero or an infinity below zero keeps its sign only to an odd power.
    Power(PowerRules),
    /// A maths function of 64-bit floating-point numbers. As for a power, the answer is only near the exact one.
    Maths(MathsRules),
    /// The length of a list of 64-bit floating-point numbers, as a vector. An empty list gives 0, a NULL list NULL, and a NULL inside the list fails.
    ListLength {
        /// How it is measured.
        of: LengthOf,
        /// What a sum too large for floating point does.
        past: PastFloat,
        /// Whether the list may be NULL or hold one.
        nulls: ListNulls,
    },
    /// The numbers of a list of 64-bit floating-point numbers multiplied from the first to the last, starting at 1 and rounding once after each. A NULL in it is skipped. A NULL list, and one of nothing but NULLs, give NULL.
    ListProduct {
        /// What a list with nothing in it gives.
        empty: EmptyProduct,
        /// What a step between two finite numbers does when its answer is too large, or too small to be anything but zero.
        past: PastFloat,
        /// Whether the list may be NULL or hold one.
        nulls: ListNulls,
    },
    /// Whether a floating-point number is NaN, infinite or finite: true or false.
    FloatCheck {
        /// The operand's width.
        width: FloatWidth,
        /// Which of the three.
        is: FloatIs,
        /// What NULL gives.
        null: CheckedNull,
    },
    /// True as 1 and false as 0, in this type. NULL stays NULL.
    TruthAsNumber(WholeType),
    /// The first floating-point number, or the second where the first is one of those `replaces` names.
    FloatReplace {
        /// The width of both and of the answer.
        width: FloatWidth,
        /// What the second takes the place of.
        replaces: Replaces,
        /// When the second is worked out, and so when its failure counts.
        worked_out: WorkedOut,
    },
    /// A floating-point number rounded to a whole one, which is always exact. Infinity and NaN stay as they are.
    FloatRound {
        /// The width of the operand and of the answer.
        width: FloatWidth,
        /// How a number between two whole ones is rounded.
        rounding: Rounding,
        /// The sign of an answer that is zero.
        zero: ZeroSign,
    },
    /// A floating-point number rounded to a written number of decimals, as one warehouse's own function does it. Infinity and NaN stay as they are, and no answer is too large.
    FloatRoundDecimals {
        /// The width of the operand and of the answer. In 32 bits only the exact number is rounded, and the answer once.
        width: FloatWidth,
        /// How many decimals are kept, from 1 to 9.
        decimals: u8,
        /// Halves away from zero, to even, or toward zero.
        rounding: Rounding,
        /// Which number is rounded.
        rule: DecimalsRule,
        /// The sign of an answer that is zero.
        zero: ZeroSign,
    },
    /// A 64-bit floating-point number rounded to a multiple of a power of ten, once, to the nearest 64-bit one. Infinity and NaN stay as they are, and no answer is too large.
    FloatRoundTens {
        /// The power of ten, from 1 to 9.
        tens: u8,
        /// Halves away from zero or to even, or toward zero.
        rounding: Rounding,
        /// Which number is rounded: the exact one or a text of it. They differ only from 2 to the 53rd on, and never for a power of 1.
        rule: DecimalsRule,
        /// The sign of an answer that is zero.
        zero: ZeroSign,
    },
    /// A 64-bit floating-point number rounded to a whole one, in a 64-bit whole-number type. One past either end of the type becomes that end, and NaN becomes 0.
    FloatToBigint {
        /// Which way it is rounded, down or up.
        rounding: Rounding,
        /// Whether the operand can be NaN or past an end.
        ends: BigintEnds,
    },
    /// A floating-point number as a decimal: the shortest text that reads back as the number, taken as 64 bits, rounded once, halves away from zero. NaN, infinity and a number the type does not hold fail.
    FloatToDecimal {
        /// The answer's type.
        result: DecimalType,
    },
    /// A number as a floating-point one.
    ToFloat {
        /// Its type.
        value: FloatSource,
        /// The width it becomes.
        width: FloatWidth,
        /// How it is rounded.
        rule: ToFloatRule,
    },
    /// The greatest or the least of two values, both converted to one type first. Of two that are equal, such as 0 and -0, the first.
    Extreme {
        /// Which of the two.
        pick: Pick,
        /// What NULL on one side does.
        nulls: Nulls,
        /// What the two values are.
        value: ExtremeOf,
    },
    /// How many bounds a number has reached, which are those at or below it. The first operand is the number. The others are the bounds, numbers written in the query, lowest first. Two equal ones both count. NULL gives NULL.
    Bucket {
        /// What is compared.
        of: BucketOf,
        /// How many bounds there are, at least one.
        bounds: u16,
        /// The answer's type.
        result: WholeType,
    },
    /// An operation on two values, as a warehouse works it out that can answer without noticing that one of them fails, on a divide by zero for one. Whether it does depends on how the table is stored.
    MayHideFailure(Hides),
    /// A whole expression as BigQuery works it out, which can give both 0 and -0. Where a stored column repeats its values, all of those zeros can come back with one sign, and an infinity that such a zero gives inside it too. This is only ever around the whole expression.
    MayLoseZeroSign,
}

/// What `ToWhole` and `ToDecimal` do with NULL.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CastNull {
    /// It stays NULL.
    Null,
    /// The query fails, as ClickHouse's does in a cast to a type that is not `Nullable`.
    Error,
    /// It stays NULL, or the query fails. ClickHouse keeps a number under each NULL, which depends on how the value was stored, and its cast of a decimal fails when that is past the type.
    NullOrError,
}

/// What `Bucket` compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BucketOf {
    /// Exact numbers, by their exact values. No bound is rounded to the number's decimals.
    Exact {
        /// The number's type.
        number: NumberType,
        /// The smallest type that holds every bound.
        bounds: DecimalType,
    },
    /// 64-bit floating-point numbers. 0 and -0 are equal.
    Double(BucketNan),
}

/// What `Bucket` gives for NaN.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BucketNan {
    /// NULL.
    Null,
    /// The last bucket, as if it were the greatest number.
    Last,
}

/// Which of the two `Common` gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommonOf {
    /// The greatest common divisor.
    Divisor,
    /// The lowest common multiple.
    Multiple,
}

/// Which numbers `Common` fails on although they have an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommonFails {
    /// None.
    Never,
    /// ClickHouse's: 0 on either side, the smallest number of a signed type beside -1 of another, and, where the answer's type is signed and has 64 bits or more, the smallest or largest number of that type on either side.
    ZeroAndLimits,
}

/// Which numbers `Remainder` fails on although they have an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RemainderFails {
    /// None.
    Never,
    /// ClickHouse's between two signed columns: the smallest number of the dividend's own type over -1, which leaves 0. Neither side is NULL there.
    SmallestOverMinusOne,
    /// None, but the answer is NULL there instead of 0: ClickHouse's `moduloOrNull`.
    NullOnSmallestOverMinusOne,
}

/// Which of two values `Extreme` gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pick {
    /// The greatest.
    Greatest,
    /// The least.
    Least,
}

/// What NULL on one side of `Extreme` gives. NULL on both always gives NULL.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Nulls {
    /// The other side.
    Skipped,
    /// NULL.
    NullIfAny,
    /// NULL when it is the first. Writers use this where the second is a number written in the query, which is never NULL.
    NullIfFirst,
    /// NULL when it is the second, where the first is such a number.
    NullIfSecond,
}

/// What `Extreme` compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExtremeOf {
    /// Exact numbers. One that `result` cannot hold is an error, whichever side is the answer.
    Exact {
        /// The first one's type.
        left: NumberType,
        /// The second one's type.
        right: NumberType,
        /// The type both become. It has every decimal of both.
        result: NumberType,
    },
    /// Floating-point numbers of one width.
    Float {
        /// Their width.
        width: FloatWidth,
        /// What NaN on one side does.
        nan: NanBeside,
    },
}

/// What NaN beside a number gives in `Extreme`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NanBeside {
    /// NaN.
    Wins,
    /// The number.
    Skipped,
    /// The first side, whichever of the two is NaN.
    First,
}

/// A warehouse's own functions for `Extreme`.
#[derive(Clone, Copy, Debug)]
pub struct ExtremeFunctions {
    /// The text before the two sides, for the greatest.
    pub greatest: &'static str,
    /// The text before the two sides, for the least.
    pub least: &'static str,
    /// The text after the two sides.
    pub close: &'static str,
    /// What they do with NULL.
    pub nulls: Nulls,
    /// The type a side or an answer has there.
    pub stored: StoredType,
    /// Whether they put two decimals in the last type, or one that holds as much, without being told.
    pub by_itself: fn(DecimalType, DecimalType, DecimalType) -> bool,
    /// A side in another type.
    pub cast: CastSide,
}

/// What `ListLength` gives. Sums are added in any order, so their last digits are not certain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LengthOf {
    /// The sum of the numbers without their signs. NaN gives NaN.
    Sizes,
    /// The square root of the sum of the squares, each rounded to 64 bits first. So a square can be infinity or 0 where the length itself would not be. NaN gives NaN.
    Squares,
    /// The sum of the squares itself, 0 only where every square rounds to 0. NaN gives NaN.
    SquaresSum,
    /// The largest number without its sign. NaN is skipped, and a list of nothing else gives 0.
    Largest,
}

/// What `ListProduct` gives for a list with nothing in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EmptyProduct {
    /// NULL.
    Null,
    /// 0, which is ClickHouse's.
    Zero,
}

/// What is known about NULL in the list of `ListLength` or `ListProduct`. A column's type does not say, so a reader only claims `Never` where its warehouse cannot hold one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ListNulls {
    /// The list may be NULL or hold a NULL.
    Possible,
    /// Neither the list nor anything in it is ever NULL.
    Never,
}

/// What is known about the operand of `FloatToBigint`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BigintEnds {
    /// It may be NaN, or past an end.
    Possible,
    /// It is never NaN and never past an end, such as a quotient of a 32-bit whole number.
    Never,
}

/// What `FloatCheck` looks for. Every floating-point number is exactly one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FloatIs {
    /// Not a number.
    Nan,
    /// Infinity, of either sign.
    Infinite,
    /// Neither of them.
    Finite,
}

/// What `FloatReplace` replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Replaces {
    /// NaN. NULL stays NULL.
    Nan,
    /// NaN, either infinity, and NULL.
    NotFiniteOrNull,
}

/// When `FloatReplace` works out its second side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WorkedOut {
    /// Only for a row that needs it.
    WhenNeeded,
    /// For every row, so its failure counts even where it is not the answer.
    Always,
}

/// What `FloatCheck` gives for NULL.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CheckedNull {
    /// NULL.
    Null,
    /// False, as Databricks does.
    False,
}

/// How many bits a floating-point number has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FloatWidth {
    /// 32: about 7 digits.
    Single,
    /// 64: about 15 digits.
    Double,
}

/// What an answer does when it is not zero, infinite or NaN, but its width cannot hold it. An infinite operand is not such a case.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PastFloat {
    /// Too large becomes infinity, and too small becomes zero.
    InfinityOrZero,
    /// Too large fails, and too small becomes zero.
    ErrorOrZero,
    /// Too large, from two finite numbers, becomes NULL, and too small becomes zero. A failure on the way to an operand still fails.
    NullOrZero,
    /// Both fail.
    Error,
}

/// What dividing a floating-point number by zero does. NULL divided by zero is NULL.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FloatOnZero {
    /// Infinity with the sign both operands give it, or NaN for zero and NaN.
    InfinityOrNan,
    /// The query fails.
    Error,
    /// The query fails, but NaN divided by zero is NaN.
    ErrorUnlessNan,
    /// NULL, whatever is divided.
    Null,
    /// Zero, whatever is divided but NULL.
    Zero,
    /// Zero, whatever is divided but NULL. A NULL divisor gives zero too.
    ZeroEvenIfDivisorNull,
}

/// How `FloatRemainder` is worked out. The two agree only on some numbers: 1e17 and 11 leave 10 or 16.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FloatRemainderRule {
    /// Exactly, as C's `fmod` does. The answer has the dividend's sign, zero included, and an infinite divisor leaves a finite dividend as it is. Both sides and the answer have this width, which always holds the answer.
    Exact(FloatWidth, FloatDivisor),
    /// As `a - b * trunc(a / b)` between 64-bit numbers, with every step rounded to 64 bits. An infinite divisor gives NaN, and a zero has the sign those steps give it. A step too large or too small does what this says.
    Divided(PastFloat),
    /// As `Exact` between 64-bit numbers. Below zero, the divisor is added and the exact remainder is taken once more, as Databricks's `pmod` does. -5 and 3 leave 1, but -5 and -3 leave -2. The sum can go past the limits: -1e308 and -1.7e308 leave NaN.
    ExactPlusDivisor,
    /// As `Divided`. Below zero, the divisor without its sign is added, as ClickHouse's `positiveModulo` does. It fails where the divisor is the lowest number of all and the dividend is between that and zero.
    DividedPlusSize(PastFloat),
}

/// What is known about the divisor of an exact `FloatRemainder`. A recipe never sees the divisor itself, so this is how it learns that a shorter one is exact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FloatDivisor {
    /// Nothing.
    Any,
    /// It is written in the query, and without its sign it is 2 to this power, from -1074 to 1023. SQL is refused when the divisor is another number.
    PowerOfTwo(i16),
}

/// The number `Sign` is asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SignOf {
    /// An exact number.
    Exact(NumberType),
    /// A floating-point number.
    Float {
        /// Its width.
        width: FloatWidth,
        /// What NaN gives.
        nan: NanSign,
    },
}

/// What `Sign` gives for NaN.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NanSign {
    /// 0.
    Zero,
    /// 1, as ClickHouse answers.
    One,
}

/// The type of `Sign`'s answer. Each holds -1, 0 and 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SignType {
    /// An exact one.
    Exact(NumberType),
    /// A 64-bit floating-point number, whose zero has no sign.
    Double,
}

/// Which number is rounded when a floating-point one is rounded to decimals. 2.675 is stored as a little less, so two of these give 2.67 and one gives 2.68.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DecimalsRule {
    /// The exact number that is stored, as BigQuery does.
    Exact,
    /// The shortest decimal text that reads back as the number, as Databricks does.
    ShortestText,
    /// A decimal text that reads back as the number, as Databricks does for hundreds and up. From 2 to the 53rd on it has no one text: a stored row uses the shortest, and a row written in the query often the exact number. So no other warehouse's SQL is the same.
    AnyText,
    /// The number times a power of ten, rounded once to 64 bits, as DuckDB does. Where that is a half that the exact product is below, it goes toward zero. The whole number is divided again. A product too large leaves the number as it is.
    Product,
    /// The same without looking at the exact product, as Snowflake does, for a number below 2 to the 52nd. A larger one stays as it is. No reader gives it: it is what Snowflake has in place of the others.
    NearestProduct,
}

/// The sign of a zero answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ZeroSign {
    /// The operand's: -0.4 rounds to -0.
    Kept,
    /// None: -0.4 rounds to 0, and -0 itself becomes 0.
    Dropped,
}

/// The type a floating-point number is made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FloatSource {
    /// An exact number.
    Exact(NumberType),
    /// A 32-bit floating-point number.
    Single,
    /// A 64-bit floating-point number, which 32 bits round to the nearest.
    Double,
}

/// How an exact number becomes a floating-point one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToFloatRule {
    /// The nearest one, and of two as near, the one whose last bit is 0.
    Nearest,
    /// All its digits as a whole number become the nearest 64-bit number, which is divided by the 64-bit number nearest to the power of ten its decimals are. Each is rounded as `Nearest` says.
    DigitsThenDivide,
    /// The same, but the digits are first rounded to 64 significant bits and only then to the 53 a 64-bit number has, as ClickHouse does. It matters only to numbers of 20 digits or more.
    LongDigitsThenDivide,
}

/// Beside what a warehouse may not notice a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hides {
    /// A value it knows to be NULL in every row or, in a multiply, zero in every row, as Snowflake does.
    BesideZeroOrNull,
    /// A first value that is NULL in every row of a block, as DuckDB does.
    AfterNull,
    /// A value that is NULL, as BigQuery, Databricks and PostgreSQL do.
    BesideNull,
    /// A value that is NULL, but not a zero divisor, as the functions of BigQuery and Snowflake that do not fail on zero do.
    BesideNullNotZero,
}

/// A whole-number type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WholeType {
    /// Bits in all: 8, 16, 32, 64, 128 or 256.
    pub bits: u16,
    /// Whether it holds numbers below zero.
    pub signed: bool,
}

/// The type a warehouse keeps a number in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NumberType {
    /// An exact decimal.
    Decimal(DecimalType),
    /// A whole number.
    Whole(WholeType),
}

/// What the digits of a number below zero are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DigitsBelowZero {
    /// A minus sign, then the digits of its size.
    MinusSign,
    /// The digits of 2 to the power of this many bits more than it is, so -1 has every bit set.
    Bits(u16),
    /// The query fails.
    Error,
    /// NULL.
    Null,
}

/// The size of the letters used as digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Letters {
    /// A to Z.
    Capital,
    /// a to z.
    Small,
}

/// What a whole-number answer outside its type does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PastType {
    /// The query fails.
    Error,
    /// The answer wraps round to a wrong number without an error, as ClickHouse's does.
    Wraps,
    /// The answer is NULL. A failure on the way to an operand still fails.
    Null,
}

/// What a number rounded to one outside its type does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PastRounding {
    /// The query fails.
    Error,
    /// The answer wraps round to a wrong number without an error, as ClickHouse's signed ones do.
    Wraps,
    /// What is added to round wraps round in 128 bits, and then digits are cut off, as Snowflake's `ROUND` does. The answer of its `FLOOR` and `CEIL` of a number without decimals wraps round itself. Both are wrong, without an error.
    WrapsBeforeCut,
    /// The answer is the next multiple below, which is wrong, without an error, as ClickHouse's unsigned ones are.
    MultipleBelow,
    /// The answer is NULL. A failure on the way to an operand still fails.
    Null,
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
    /// The same, and an answer with more digits before the point than the result holds is NULL. A failure on the way to an operand still fails.
    ExactOrNull,
    /// Every step is exact, and the answer is held in signed 128 bits of last decimals, as 38 digits are on Snowflake. So some numbers with one more digit are kept, and one past the bits fails. A side that is given more decimals first fails past 38 digits.
    HeldIn128,
    /// In signed 128-bit whole numbers of last decimals, as ClickHouse does. Writing a side of an add or subtract with the result's decimals wraps round without an error, then adding or subtracting them fails when it does not fit. A product wraps round without an error.
    Signed128,
}

/// Where a decimal type ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DecimalEnd {
    /// At its digits.
    Digits,
    /// At signed 128 bits of its last decimals.
    Signed128,
}

/// Which digits the square root of a decimal keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RootDigits {
    /// 9 after the point, halves away from zero.
    Nine,
    /// 9 after the point, as BigQuery works them out: in binary, with 94 digits after the point, so the last one can be 1 off. It is never off for a number of at most 8 digits before the point.
    NineInBinary,
    /// As many as PostgreSQL picks from the value: 15, 2 fewer for each further group of 4 digits before the point and 2 more for each group of 4 zeros after it, but never fewer than the value has. Halves go away from zero.
    ByValue,
}

/// What the square root of a number below zero gives. NaN is not below zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BelowZero {
    /// It fails.
    Error,
    /// NaN.
    Nan,
    /// NULL.
    Null,
}

/// Which maths function, and what one warehouse gives where others do not agree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MathsRules {
    /// The function.
    pub function: MathsFunction,
    /// What an answer that floating point cannot hold does.
    pub past: PastFloat,
    /// The most neighbouring 64-bit floating-point numbers the answer may be from the exact one rounded once. It comes from what was measured, and is not a promise.
    pub measured_max_ulps: u8,
}

/// The functions of `Maths`. NaN gives NaN, and NULL gives NULL.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MathsFunction {
    /// The square root of both squares added up, as C's `hypot` gives it: only the answer itself can be too large, and an infinity beside NaN gives infinity.
    LongSide,
    /// The natural logarithm of 1 plus the operand, close for a tiny one too.
    LogOfOnePlus(MinusOneAndBelow),
    /// 1 divided by the cosine. NaN for an infinity.
    Secant,
    /// 1 divided by the sine. NaN for an infinity.
    Cosecant(AtZero),
    /// Twice the area under the bell curve `exp(-x * x) / sqrt(pi)` from 0 to the operand: `erf`.
    ErrorFunction,
    /// 1 less the error function, close for a tiny answer too: `erfc`.
    ErrorFunctionRest,
    /// Gamma, which is the factorial of a whole number less 1.
    Gamma(AtPole),
    /// The natural logarithm of the size of gamma.
    LogGamma(AtPole),
    /// 2 to the power of the operand. ClickHouse's `exp2` can differ from its `pow` in the last digit.
    PowerOfTwo,
}

/// What gamma and its logarithm give where gamma has no value: for zero, for a whole number below it, and for minus infinity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AtPole {
    /// It fails, but the logarithm for minus infinity is infinity.
    Error,
    /// Gamma is infinity with the sign of a zero, and NaN for the others. Its logarithm is infinity for all of them.
    Float,
}

/// What the logarithm of 1 plus a number gives for -1 and every number below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MinusOneAndBelow {
    /// NULL.
    Null,
    /// Minus infinity for -1, and NaN below it.
    Float,
}

/// What a cosecant gives for zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AtZero {
    /// It fails.
    Error,
    /// Infinity with the sign of the zero.
    Infinity,
    /// NULL.
    Null,
}

/// What a power gives in the cases warehouses do not agree on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PowerRules {
    /// 0 to a finite power below zero. To an odd one, the infinity has the sign of the 0.
    pub zero_to_negative: PowerLimit,
    /// 0 to the power of minus infinity.
    pub zero_to_minus_infinity: PowerLimit,
    /// A finite number below zero to a finite power that is not whole.
    pub negative_to_fraction: BelowZero,
    /// Minus infinity to such a power.
    pub minus_infinity_to_fraction: PowerLimit,
    /// A number below zero, or minus infinity, to the power of NaN.
    pub negative_to_nan: BelowZero,
    /// 1 to the power of NaN, and 1 or -1 to the power of an infinity.
    pub one: OnePower,
    /// What an answer that floating point cannot hold does.
    pub past: PastFloat,
    /// The most neighbouring 64-bit floating-point numbers the answer may be from the exact one rounded once. It comes from what was measured, and is not a promise.
    pub measured_max_ulps: u8,
    /// The same for a base whose size is within 1/16 of 1, where a huge exponent makes ClickHouse less exact.
    pub measured_max_ulps_near_one: u8,
}

/// What a power gives where its exact answer is infinite or zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PowerLimit {
    /// It fails.
    Error,
    /// Infinity or zero.
    Float,
    /// NULL.
    Null,
}

/// What 1 gives to a power that is not a number, or infinite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OnePower {
    /// 1.
    One,
    /// NaN.
    Nan,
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
    /// To the nearest number that is not larger.
    Down,
    /// To the nearest number that is not smaller.
    Up,
}

/// The sign of a remainder other than zero. Its size is always less than the divisor's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RemainderSign {
    /// The dividend's: -7 and 3 leave -1, and 7 and -3 leave 1.
    Dividend,
    /// Never negative: -7 and 3 leave 2, and so do -7 and -3.
    NeverNegative,
    /// Negative only when both numbers are, as Databricks' `pmod` answers: -7 and 3 leave 2, but -7 and -3 leave -1.
    NegativeWhenBothAre,
    /// The same, but worked out as Databricks does between INT or BIGINT: it adds the divisor to a negative remainder even when the divisor is negative too, and a sum past the wider type wraps round to a wrong number without an error.
    NegativeWhenBothAreOrWraps,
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
    /// The answer is NULL, and so is one with more digits before the point than the result holds.
    NullOrTooLarge,
    /// The answer is zero, unless the dividend is NULL: that answer is NULL.
    Zero,
    /// The same, and a NULL divisor counts as zero.
    ZeroEvenIfDivisorNull,
    /// The answer is zero as for `Zero`, and so is a whole number the result does not hold.
    ZeroOrTooLarge,
}

/// The functions of `SeededRandom`, each by its own name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SeededFunction {
    /// Snowflake's `RANDOM`: a signed 64-bit whole number.
    SnowflakeRandom,
    /// Databricks's `rand`: a 64-bit floating-point number from 0 up to 1.
    DatabricksRand,
    /// Databricks's `random`, which is also from 0 up to 1.
    DatabricksRandom,
    /// Databricks's `randn`: a 64-bit floating-point number around 0, of any size.
    DatabricksRandn,
}
