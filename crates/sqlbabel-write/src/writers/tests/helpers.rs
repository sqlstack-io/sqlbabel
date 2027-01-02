use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::models::{
    AtZero, BelowZero, CastNull, CheckedNull, CommonFails, CommonOf, DecimalType, DigitsBelowZero,
    DivideResult, ExtremeOf, FloatIs, FloatOnZero, FloatRemainderRule, FloatSource, FloatWidth,
    Hides, LengthOf, Letters, ListNulls, MathsFunction, MathsRules, Nulls, NumberType, OnZero,
    OnePower, Operation, Operator, PastFloat, PastRounding, PastType, Pick, PowerLimit, PowerRules,
    RemainderFails, RemainderSign, Replaces, RootDigits, Rounding, SeededFunction, Steps,
    ToFloatRule, WholeType, WorkedOut,
};
use sqlbabel_tree::tree::models::{Column, DecimalConstant, Node, Value};

pub(crate) const DIGIT: DecimalType = DecimalType {
    precision: 1,
    scale: 0,
};

const MOST_DIGITS: DecimalType = DecimalType {
    precision: 38,
    scale: 0,
};

const WIDE: DecimalType = DecimalType {
    precision: 60,
    scale: 5,
};

const SHORT: WholeType = WholeType {
    bits: 32,
    signed: true,
};

/// PostgreSQL's `+`, `-` or `*`, which keeps every digit of two 38-digit sides with these decimals.
pub(crate) fn postgres_arithmetic(operator: Operator, left: u8, right: u8) -> Node {
    let kind = |scale: u8| DecimalType {
        precision: 38,
        scale,
    };
    Node::Operation {
        operation: Operation::Arithmetic {
            operator,
            left: kind(left),
            right: kind(right),
            result: exact_result(operator, kind(left), kind(right)).unwrap_or(DIGIT),
            steps: Steps::Exact,
        },
        operands: vec![
            Node::Value(Value::Integer(1)),
            Node::Value(Value::Integer(3)),
        ],
    }
}

/// PostgreSQL's `to_hex` of a 32-bit number, in capital letters.
pub(crate) fn short_hex(node: Node) -> Node {
    Node::Operation {
        operation: Operation::WholeDigits {
            value: SHORT,
            base: 16,
            below_zero: DigitsBelowZero::Bits(32),
            letters: Letters::Capital,
            whole_groups_of: 1,
        },
        operands: vec![node],
    }
}

/// `node` plus the column `b`, all in 32 bits.
pub(crate) fn short_sum(node: Node) -> Node {
    Node::Operation {
        operation: Operation::WholeArithmetic {
            operator: Operator::Add,
            left: SHORT,
            right: SHORT,
            result: SHORT,
            past: PastType::Error,
        },
        operands: vec![node, plain_column("b")],
    }
}

/// The column `a` of 64 bits cast to 8 bits without a sign.
pub(crate) fn short_cast(past: PastType, null: CastNull) -> Node {
    Node::Operation {
        operation: Operation::ToWhole {
            value: NumberType::Whole(WholeType {
                bits: 64,
                signed: true,
            }),
            result: WholeType {
                bits: 8,
                signed: false,
            },
            past,
            null,
        },
        operands: vec![plain_column("a")],
    }
}

/// The column `a` of 64 bits cast to a decimal of 60 digits.
pub(crate) fn wide_cast(null: CastNull) -> Node {
    Node::Operation {
        operation: Operation::ToDecimal {
            value: NumberType::Whole(WholeType {
                bits: 64,
                signed: true,
            }),
            result: WIDE,
            null,
        },
        operands: vec![plain_column("a")],
    }
}

/// `node`, a decimal of 60 digits, with the other sign.
pub(crate) fn wide_negate(node: Node) -> Node {
    Node::Operation {
        operation: Operation::Negate {
            value: WIDE,
            past: PastType::Error,
        },
        operands: vec![node],
    }
}

/// The decimal column `a` cast to 8 bits without a sign, as ClickHouse does it: on the number it keeps under a NULL too.
pub(crate) fn decimal_cast() -> Node {
    Node::Operation {
        operation: Operation::ToWhole {
            value: NumberType::Decimal(DecimalType {
                precision: 10,
                scale: 0,
            }),
            result: WholeType {
                bits: 8,
                signed: false,
            },
            past: PastType::Error,
            null: CastNull::NullOrError,
        },
        operands: vec![plain_column("a")],
    }
}

/// `node`, an 8-bit number without a sign, over `divisor`.
pub(crate) fn short_divide(node: Node, divisor: Node) -> Node {
    let kind = |bits: u16, signed: bool| NumberType::Whole(WholeType { bits, signed });
    Node::Operation {
        operation: Operation::WholeDivide {
            dividend: kind(8, false),
            divisor: kind(64, true),
            result: kind(64, true),
            on_zero: OnZero::Error,
        },
        operands: vec![node, divisor],
    }
}

/// The 1 bits of a 64-bit column with this name.
pub(crate) fn bits_of(name: &str) -> Node {
    let kind = WholeType {
        bits: 64,
        signed: true,
    };
    Node::Operation {
        operation: Operation::CountBits {
            value: kind,
            counted: 64,
            result: kind,
        },
        operands: vec![plain_column(name)],
    }
}

/// `a inner b`, NULL past 64 bits, then `outer 1`, which fails there.
pub(crate) fn around_safe(inner: Operator, outer: Operator) -> Node {
    beside_number(outer, whole_step(inner, PastType::Null), 1)
}

/// The same around a safe add, with a step beside `number` between the two.
pub(crate) fn around_safe_beside(between: Operator, number: i64, outer: Operator) -> Node {
    let safe = whole_step(Operator::Add, PastType::Null);
    beside_number(outer, beside_number(between, safe, number), 1)
}

/// `node` and a written number, in a step that fails past 64 bits.
fn beside_number(operator: Operator, node: Node, number: i64) -> Node {
    Node::Operation {
        operation: whole_operation(operator, PastType::Error),
        operands: vec![node, Node::Value(Value::Integer(number))],
    }
}

fn whole_step(operator: Operator, past: PastType) -> Node {
    Node::Operation {
        operation: whole_operation(operator, past),
        operands: ["a", "b"].map(plain_column).to_vec(),
    }
}

fn whole_operation(operator: Operator, past: PastType) -> Operation {
    let kind = WholeType {
        bits: 64,
        signed: true,
    };
    Operation::WholeArithmetic {
        operator,
        left: kind,
        right: kind,
        result: kind,
        past,
    }
}

/// BigQuery's safe multiply of two floating-point columns.
pub(crate) fn safe_float_multiply() -> Node {
    Node::Operation {
        operation: Operation::FloatArithmetic {
            operator: Operator::Multiply,
            width: FloatWidth::Double,
            past: PastFloat::NullOrZero,
        },
        operands: ["a", "b"].map(plain_column).to_vec(),
    }
}

/// A safe add of two decimals with 38 digits, of these scales.
pub(crate) fn safe_decimal_add(left: u8, right: u8, result: DecimalType) -> Node {
    let side = |scale: u8| DecimalType {
        precision: 38,
        scale,
    };
    Node::Operation {
        operation: Operation::Arithmetic {
            operator: Operator::Add,
            left: side(left),
            right: side(right),
            result,
            steps: Steps::ExactOrNull,
        },
        operands: ["a", "b"].map(plain_column).to_vec(),
    }
}

/// DuckDB's `gcd` of two 64-bit columns, inside a `TRY`.
pub(crate) fn try_common() -> Node {
    let kind = WholeType {
        bits: 64,
        signed: true,
    };
    Node::Operation {
        operation: Operation::Common {
            of: CommonOf::Divisor,
            left: kind,
            right: kind,
            result: kind,
            past: PastType::Null,
            fails: CommonFails::Never,
        },
        operands: vec![plain_column("a"), plain_column("b")],
    }
}

/// ClickHouse's `gcd` or `lcm` of two 64-bit columns.
pub(crate) fn clickhouse_common(of: CommonOf, past: PastType) -> Node {
    let kind = WholeType {
        bits: 64,
        signed: true,
    };
    Node::Operation {
        operation: Operation::Common {
            of,
            left: kind,
            right: kind,
            result: kind,
            past,
            fails: CommonFails::ZeroAndLimits,
        },
        operands: vec![plain_column("a"), plain_column("b")],
    }
}

/// ClickHouse's `%` of two 64-bit columns.
pub(crate) fn clickhouse_remainder() -> Node {
    remainder_that(RemainderFails::SmallestOverMinusOne)
}

/// ClickHouse's `moduloOrNull` of two 64-bit columns.
pub(crate) fn null_remainder() -> Node {
    remainder_that(RemainderFails::NullOnSmallestOverMinusOne)
}

fn remainder_that(fails: RemainderFails) -> Node {
    let int = NumberType::Whole(WholeType {
        bits: 64,
        signed: true,
    });
    Node::Operation {
        operation: Operation::Remainder {
            dividend: int,
            divisor: int,
            result: int,
            sign: RemainderSign::Dividend,
            on_zero: OnZero::Null,
            fails,
        },
        operands: ["a", "b"].map(plain_column).to_vec(),
    }
}

/// Two 64-bit whole numbers added into 64 bits.
pub(crate) fn whole_add(past: PastType) -> Node {
    whole_step(Operator::Add, past)
}

/// ClickHouse's rounding of an unsigned column to tens, which gives 250 for 255.
pub(crate) fn unsigned_round() -> Node {
    let kind = WholeType {
        bits: 8,
        signed: false,
    };
    Node::Operation {
        operation: Operation::WholeRound {
            value: kind,
            digits: -1,
            rounding: Rounding::HalfAwayFromZero,
            result: kind,
            past: PastRounding::MultipleBelow,
        },
        operands: vec![Node::Column(Column {
            relation: None,
            name: "a".to_owned(),
        })],
    }
}

/// ClickHouse's divide of two 64-bit floating-point numbers, which never fails.
pub(crate) fn float_divide(dividend: Node, divisor: Node) -> Node {
    Node::Operation {
        operation: Operation::FloatDivide {
            width: FloatWidth::Double,
            on_zero: FloatOnZero::InfinityOrNan,
            past: PastFloat::InfinityOrZero,
        },
        operands: vec![dividend, divisor],
    }
}

/// `node`, a number of this type, turned into 64-bit floating point.
pub(crate) fn as_float(node: Node, value: NumberType, rule: ToFloatRule) -> Node {
    Node::Operation {
        operation: Operation::ToFloat {
            value: FloatSource::Exact(value),
            width: FloatWidth::Double,
            rule,
        },
        operands: vec![node],
    }
}

/// BigQuery's `a * a + b`, whose product has 4 decimals in a type with 9.
pub(crate) fn bigquery_square_plus() -> Node {
    let kind = |precision: u8, scale: u8| DecimalType { precision, scale };
    let column = |name: &str| {
        Node::Column(Column {
            relation: None,
            name: name.to_owned(),
        })
    };
    let square = Node::Operation {
        operation: Operation::Arithmetic {
            operator: Operator::Multiply,
            left: kind(10, 2),
            right: kind(10, 2),
            result: kind(38, 9),
            steps: Steps::Exact,
        },
        operands: vec![column("a"), column("a")],
    };
    Node::Operation {
        operation: Operation::Arithmetic {
            operator: Operator::Add,
            left: kind(38, 9),
            right: kind(33, 1),
            result: kind(76, 38),
            steps: Steps::Exact,
        },
        operands: vec![square, column("b")],
    }
}

/// BigQuery's `(a + 1) / NULLIF(b, 0)` on whole `NUMERIC(29, 0)` columns. The sum's type has 9 decimals and the sum has none.
pub(crate) fn bigquery_sum_over_nullif() -> Node {
    let kind = |precision: u8, scale: u8| DecimalType { precision, scale };
    let column = |name: &str| {
        Node::Column(Column {
            relation: None,
            name: name.to_owned(),
        })
    };
    let sum = Node::Operation {
        operation: Operation::Arithmetic {
            operator: Operator::Add,
            left: kind(29, 0),
            right: kind(1, 0),
            result: kind(38, 9),
            steps: Steps::Exact,
        },
        operands: vec![column("a"), Node::Value(Value::Integer(1))],
    };
    Node::Operation {
        operation: Operation::ExactDivide {
            dividend: kind(38, 9),
            divisor: kind(29, 0),
            result: DivideResult::Fixed(kind(38, 9)),
            rounding: Rounding::HalfAwayFromZero,
            on_zero: OnZero::Null,
        },
        operands: vec![sum, column("b")],
    }
}

/// BigQuery's multiply of a BIGNUMERIC and a digit. Its answer's type has 76 digits, but no answer needs more than 20.
pub(crate) fn bigquery_multiply() -> Node {
    Node::Operation {
        operation: Operation::Arithmetic {
            operator: Operator::Multiply,
            left: DecimalType {
                precision: 19,
                scale: 18,
            },
            right: DIGIT,
            result: DecimalType {
                precision: 76,
                scale: 38,
            },
            steps: Steps::Exact,
        },
        operands: vec![
            Node::Value(Value::Integer(1)),
            Node::Value(Value::Integer(3)),
        ],
    }
}

/// PostgreSQL's own divide, whose values decide its decimals.
pub(crate) fn postgres_divide(dividend: Node) -> Node {
    Node::Operation {
        operation: Operation::ExactDivide {
            dividend: DIGIT,
            divisor: DIGIT,
            result: DivideResult::NumericQuotientScale,
            rounding: Rounding::HalfAwayFromZero,
            on_zero: OnZero::Error,
        },
        operands: vec![dividend, Node::Value(Value::Integer(3))],
    }
}

/// A divide of 99999.9999 at most, kept to one decimal and `whole` digits before the point.
pub(crate) fn divide_to_one_decimal(whole: u8) -> Node {
    Node::Operation {
        operation: Operation::ExactDivide {
            dividend: DecimalType {
                precision: 9,
                scale: 4,
            },
            divisor: DecimalType {
                precision: 5,
                scale: 0,
            },
            result: DivideResult::Fixed(DecimalType {
                precision: whole + 1,
                scale: 1,
            }),
            rounding: Rounding::HalfToEven,
            on_zero: OnZero::Error,
        },
        operands: vec![
            Node::Value(Value::Decimal(DecimalConstant {
                unscaled: 999_999_999,
                scale: 4,
            })),
            Node::Value(Value::Integer(1)),
        ],
    }
}

/// ClickHouse's own divide, two decimals cut off.
pub(crate) fn clickhouse_divide(on_zero: OnZero, dividend: Node, divisor: Node) -> Node {
    let kind = DecimalType {
        precision: 9,
        scale: 2,
    };
    Node::Operation {
        operation: Operation::ExactDivide {
            dividend: kind,
            divisor: DIGIT,
            result: DivideResult::Fixed(kind),
            rounding: Rounding::TowardZero,
            on_zero,
        },
        operands: vec![dividend, divisor],
    }
}

/// Databricks's `try_divide` of a whole number with this many digits by a number with 5 decimals. The answer has room for 32 digits before the point.
pub(crate) fn safe_divide(digits: u8) -> Node {
    Node::Operation {
        operation: Operation::ExactDivide {
            dividend: DecimalType {
                precision: digits,
                scale: 0,
            },
            divisor: DecimalType {
                precision: 10,
                scale: 5,
            },
            result: DivideResult::Fixed(DecimalType {
                precision: 38,
                scale: 6,
            }),
            rounding: Rounding::HalfAwayFromZero,
            on_zero: OnZero::NullOrTooLarge,
        },
        operands: vec![plain_column("a"), plain_column("b")],
    }
}

/// BigQuery's `SAFE.DIV` of two whole numbers.
pub(crate) fn safe_whole_divide() -> Node {
    let kind = NumberType::Whole(WholeType {
        bits: 64,
        signed: true,
    });
    Node::Operation {
        operation: Operation::WholeDivide {
            dividend: kind,
            divisor: kind,
            result: kind,
            on_zero: OnZero::NullOrTooLarge,
        },
        operands: vec![plain_column("a"), plain_column("b")],
    }
}

/// BigQuery's `SAFE.ROUND` of a NUMERIC to tens.
pub(crate) fn safe_round() -> Node {
    let kind = DecimalType {
        precision: 38,
        scale: 9,
    };
    Node::Operation {
        operation: Operation::Round {
            value: kind,
            digits: -1,
            rounding: Rounding::HalfAwayFromZero,
            result: kind,
            past: PastRounding::Null,
        },
        operands: vec![plain_column("a")],
    }
}

/// The greatest of a digit and `node`.
pub(crate) fn greatest_beside_digit(nulls: Nulls, node: Node) -> Node {
    let kind = DecimalType {
        precision: 9,
        scale: 2,
    };
    Node::Operation {
        operation: Operation::Extreme {
            pick: Pick::Greatest,
            nulls,
            value: ExtremeOf::Exact {
                left: NumberType::Decimal(DIGIT),
                right: NumberType::Decimal(kind),
                result: NumberType::Decimal(kind),
            },
        },
        operands: vec![plain_column("n"), node],
    }
}

/// A divide of two columns, each a digit, which fails on a zero.
pub(crate) fn digit_divide() -> Node {
    let column = |name: &str| {
        Node::Column(Column {
            relation: None,
            name: name.to_owned(),
        })
    };
    Node::Operation {
        operation: Operation::ExactDivide {
            dividend: DIGIT,
            divisor: DIGIT,
            result: DivideResult::Fixed(DIGIT),
            rounding: Rounding::HalfToEven,
            on_zero: OnZero::Error,
        },
        operands: vec![column("a"), column("b")],
    }
}

/// A column times that divide.
pub(crate) fn column_times_divide() -> Node {
    let column = Node::Column(Column {
        relation: None,
        name: "n".to_owned(),
    });
    Node::Operation {
        operation: Operation::Arithmetic {
            operator: Operator::Multiply,
            left: DIGIT,
            right: DIGIT,
            result: DecimalType {
                precision: 2,
                scale: 0,
            },
            steps: Steps::Exact,
        },
        operands: vec![column, digit_divide()],
    }
}

/// A column of the only table.
pub(crate) fn plain_column(name: &str) -> Node {
    Node::Column(Column {
        relation: None,
        name: name.to_owned(),
    })
}

/// A sum of two columns of 38 digits, which can have 39.
pub(crate) fn whole_sum() -> Node {
    Node::Operation {
        operation: Operation::Arithmetic {
            operator: Operator::Add,
            left: MOST_DIGITS,
            right: MOST_DIGITS,
            result: MOST_DIGITS,
            steps: Steps::Exact,
        },
        operands: ["a", "b"].map(plain_column).to_vec(),
    }
}

/// A sum of two 38-digit columns rounded to tens, which gives a number of the other sign past 38 digits.
pub(crate) fn wrapping_round(past: PastRounding) -> Node {
    Node::Operation {
        operation: Operation::Round {
            value: MOST_DIGITS,
            digits: -1,
            rounding: Rounding::HalfAwayFromZero,
            result: MOST_DIGITS,
            past,
        },
        operands: vec![whole_sum()],
    }
}

/// `node`, of 38 digits, plus a column of the same type.
pub(crate) fn plus_column(node: Node) -> Node {
    Node::Operation {
        operation: Operation::Arithmetic {
            operator: Operator::Add,
            left: MOST_DIGITS,
            right: MOST_DIGITS,
            result: MOST_DIGITS,
            steps: Steps::Exact,
        },
        operands: vec![node, plain_column("c")],
    }
}

/// Column `a` over the square root of `number`, whose failure may go unnoticed beside a NULL.
pub(crate) fn missed_root(number: Node) -> Node {
    let root = Node::Operation {
        operation: Operation::SquareRoot(BelowZero::Error),
        operands: vec![number],
    };
    Node::Operation {
        operation: Operation::MayHideFailure(Hides::BesideNull),
        operands: vec![float_divide(plain_column("a"), root)],
    }
}

/// BigQuery's divide of two floating-point numbers, which fails on zero and where the answer is too large.
pub(crate) fn bigquery_float_divide(dividend: Node, divisor: Node) -> Node {
    Node::Operation {
        operation: Operation::FloatDivide {
            width: FloatWidth::Double,
            on_zero: FloatOnZero::Error,
            past: PastFloat::ErrorOrZero,
        },
        operands: vec![dividend, divisor],
    }
}

/// What is left of the column `a` over `divisor`, which fails on zero.
pub(crate) fn float_remainder(rule: FloatRemainderRule, divisor: Node) -> Node {
    Node::Operation {
        operation: Operation::FloatRemainder {
            rule,
            on_zero: FloatOnZero::Error,
        },
        operands: vec![plain_column("a"), divisor],
    }
}

/// The square root of `number`, or NULL below zero.
pub(crate) fn safe_root(number: Node) -> Node {
    Node::Operation {
        operation: Operation::SquareRoot(BelowZero::Null),
        operands: vec![number],
    }
}

/// What is left of `dividend` over `divisor`, or NULL over zero, marked as BigQuery reads it where a number too large may go unnoticed.
pub(crate) fn missed_large(dividend: Node, divisor: Node) -> Node {
    let whole = NumberType::Whole(WholeType {
        bits: 64,
        signed: true,
    });
    Node::Operation {
        operation: Operation::MayHideFailure(Hides::BesideNull),
        operands: vec![Node::Operation {
            operation: Operation::Remainder {
                dividend: whole,
                divisor: whole,
                result: whole,
                sign: RemainderSign::Dividend,
                on_zero: OnZero::Null,
                fails: RemainderFails::Never,
            },
            operands: vec![dividend, divisor],
        }],
    }
}

/// ClickHouse's minus sign before `value`.
pub(crate) fn wrapping_negate(value: Node) -> Node {
    Node::Operation {
        operation: Operation::Negate {
            value: MOST_DIGITS,
            past: PastType::Wraps,
        },
        operands: vec![value],
    }
}

/// Databricks's `pmod` of two INT columns.
pub(crate) fn wrapping_pmod() -> Node {
    let int = NumberType::Whole(WholeType {
        bits: 32,
        signed: true,
    });
    Node::Operation {
        operation: Operation::Remainder {
            dividend: int,
            divisor: int,
            result: int,
            sign: RemainderSign::NegativeWhenBothAreOrWraps,
            on_zero: OnZero::Error,
            fails: RemainderFails::Never,
        },
        operands: ["a", "b"].map(plain_column).to_vec(),
    }
}

/// DuckDB's power of two floating-point numbers.
pub(crate) fn float_power(base: Node, exponent: Node) -> Node {
    Node::Operation {
        operation: Operation::Power(PowerRules {
            zero_to_negative: PowerLimit::Float,
            zero_to_minus_infinity: PowerLimit::Float,
            negative_to_fraction: BelowZero::Nan,
            minus_infinity_to_fraction: PowerLimit::Float,
            negative_to_nan: BelowZero::Nan,
            one: OnePower::One,
            past: PastFloat::InfinityOrZero,
            measured_max_ulps: 1,
            measured_max_ulps_near_one: 1,
        }),
        operands: vec![base, exponent],
    }
}

/// BigQuery's `SAFE.POWER` of two floating-point numbers.
pub(crate) fn safe_power(base: Node, exponent: Node) -> Node {
    Node::Operation {
        operation: Operation::Power(PowerRules {
            zero_to_negative: PowerLimit::Null,
            zero_to_minus_infinity: PowerLimit::Float,
            negative_to_fraction: BelowZero::Null,
            minus_infinity_to_fraction: PowerLimit::Float,
            negative_to_nan: BelowZero::Nan,
            one: OnePower::One,
            past: PastFloat::NullOrZero,
            measured_max_ulps: 1,
            measured_max_ulps_near_one: 1,
        }),
        operands: vec![base, exponent],
    }
}

/// BigQuery's `SAFE.CSC`.
pub(crate) fn safe_cosecant(value: Node) -> Node {
    Node::Operation {
        operation: Operation::Maths(MathsRules {
            function: MathsFunction::Cosecant(AtZero::Null),
            past: PastFloat::NullOrZero,
            measured_max_ulps: 2,
        }),
        operands: vec![value],
    }
}

/// Databricks's `hypot`.
pub(crate) fn long_side(left: Node, right: Node) -> Node {
    Node::Operation {
        operation: Operation::Maths(MathsRules {
            function: MathsFunction::LongSide,
            past: PastFloat::InfinityOrZero,
            measured_max_ulps: 2,
        }),
        operands: vec![left, right],
    }
}

/// Snowflake's `SEC`.
pub(crate) fn float_secant() -> Node {
    Node::Operation {
        operation: Operation::Maths(MathsRules {
            function: MathsFunction::Secant,
            past: PastFloat::Error,
            measured_max_ulps: 2,
        }),
        operands: vec![plain_column("a")],
    }
}

/// Whether a decimal is NaN once it is floating point.
pub(crate) fn is_nan(null: CheckedNull, node: Node) -> Node {
    Node::Operation {
        operation: Operation::FloatCheck {
            width: FloatWidth::Double,
            is: FloatIs::Nan,
            null,
        },
        operands: vec![as_float(
            node,
            NumberType::Decimal(DIGIT),
            ToFloatRule::Nearest,
        )],
    }
}

/// A column, or `other` where the column is NaN.
pub(crate) fn nan_replaced(worked_out: WorkedOut, other: Node) -> Node {
    Node::Operation {
        operation: Operation::FloatReplace {
            width: FloatWidth::Double,
            replaces: Replaces::Nan,
            worked_out,
        },
        operands: vec![plain_column("f"), other],
    }
}

/// A random number from the seed 1.
pub(crate) fn seeded(function: SeededFunction) -> Node {
    Node::Operation {
        operation: Operation::SeededRandom(function),
        operands: vec![Node::Value(Value::Integer(1))],
    }
}

/// The same without its sign, which no reader makes.
pub(crate) fn absolute_seeded(function: SeededFunction) -> Node {
    Node::Operation {
        operation: Operation::FloatAbsolute(FloatWidth::Double),
        operands: vec![seeded(function)],
    }
}

/// The largest size in a list column.
pub(crate) fn largest_size(nulls: ListNulls) -> Node {
    Node::Operation {
        operation: Operation::ListLength {
            of: LengthOf::Largest,
            past: PastFloat::InfinityOrZero,
            nulls,
        },
        operands: vec![plain_column("a")],
    }
}

/// PostgreSQL's square of a decimal.
pub(crate) fn decimal_square(precision: u8, scale: u8) -> Node {
    Node::Operation {
        operation: Operation::DecimalPower {
            value: DecimalType { precision, scale },
            exponent: 2,
        },
        operands: vec![Node::Value(Value::Integer(2))],
    }
}

/// The square root of 2 as a decimal.
pub(crate) fn decimal_root(digits: RootDigits) -> Node {
    Node::Operation {
        operation: Operation::DecimalRoot {
            value: DecimalType {
                precision: 10,
                scale: 2,
            },
            digits,
            below_zero: BelowZero::Error,
        },
        operands: vec![Node::Value(Value::Integer(2))],
    }
}

/// A cast of the column "Y", a name that Snowflake's SQL also gives to a part of its own.
pub(crate) fn float_to_decimal(result: DecimalType) -> Node {
    Node::Operation {
        operation: Operation::FloatToDecimal { result },
        operands: vec![plain_column("Y")],
    }
}
