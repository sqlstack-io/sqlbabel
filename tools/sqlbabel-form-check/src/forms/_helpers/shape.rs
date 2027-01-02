//! A tree as data, so what a requirement expects can be compared with it.

use serde_json::{Value as Json, json};
use sqlbabel_tree::operations::models::{
    AtPole, AtZero, BelowZero, BigintEnds, BucketNan, BucketOf, CastNull, CheckedNull, CommonFails,
    DecimalType, DecimalsRule, DigitsBelowZero, DivideResult, EmptyProduct, ExtremeOf,
    FloatDivisor, FloatOnZero, FloatRemainderRule, FloatSource, FloatWidth, Hides, LengthOf,
    Letters, ListNulls, MathsFunction, MathsRules, MinusOneAndBelow, NanBeside, NanSign, Nulls,
    NumberType, OnZero, OnePower, Operation, PastFloat, PastRounding, PastType, PowerLimit,
    PowerRules, RemainderFails, RemainderSign, Replaces, RootDigits, Rounding, SeededFunction,
    SignOf, SignType, Steps, ToFloatRule, WholeType, WorkedOut, ZeroSign,
};
use sqlbabel_tree::tree::models::{Node, Value};
use sqlbabel_tree::writing::main::operation_name::operation_name;

/// `node`, with every option of every operation in it.
pub(crate) fn shape(node: &Node) -> Json {
    match node {
        Node::Value(value) => constant(value),
        Node::Column(column) => match &column.relation {
            Some(relation) => json!({"column": column.name, "relation": relation}),
            None => json!({"column": column.name}),
        },
        Node::Operation {
            operation,
            operands,
        } => {
            let mut shown = operation_shape(*operation);
            if let Some(fields) = shown.as_object_mut() {
                fields.insert("operation".to_owned(), operation_name(*operation).into());
                fields.insert(
                    "operands".to_owned(),
                    operands.iter().map(shape).collect::<Vec<_>>().into(),
                );
            }
            shown
        }
    }
}

fn operation_shape(operation: Operation) -> Json {
    match operation {
        Operation::SeededRandom(function) => json!({
            "function": match function {
                SeededFunction::SnowflakeRandom => "snowflake random",
                SeededFunction::DatabricksRand => "databricks rand",
                SeededFunction::DatabricksRandom => "databricks random",
                SeededFunction::DatabricksRandn => "databricks randn",
            },
        }),
        Operation::ExactDivide {
            dividend,
            divisor,
            result,
            rounding,
            on_zero,
        } => json!({
            "dividend": decimal(dividend),
            "divisor": decimal(divisor),
            "result": match result {
                DivideResult::Fixed(kind) => decimal(kind),
                DivideResult::NumericQuotientScale => json!("by value"),
            },
            "rounding": rounding_name(rounding),
            "on_zero": zero_setting(on_zero),
        }),
        Operation::Arithmetic {
            operator: _,
            left,
            right,
            result,
            steps,
        } => json!({
            "left": decimal(left),
            "right": decimal(right),
            "result": decimal(result),
            "steps": match steps {
                Steps::Exact => "exact",
                Steps::ExactOrNull => "exact, NULL when too large",
                Steps::HeldIn128 => "exact, held in 128 bits",
                Steps::Signed128 => "signed 128-bit",
            },
        }),
        Operation::WholeDivide {
            dividend,
            divisor,
            result,
            on_zero,
        } => json!({
            "dividend": exact(dividend),
            "divisor": exact(divisor),
            "result": exact(result),
            "on_zero": zero_setting(on_zero),
        }),
        Operation::Remainder {
            dividend,
            divisor,
            result,
            sign,
            on_zero,
            fails,
        } => json!({
            "dividend": exact(dividend),
            "divisor": exact(divisor),
            "result": exact(result),
            "sign": match sign {
                RemainderSign::Dividend => "the dividend's",
                RemainderSign::NeverNegative => "never negative",
                RemainderSign::NegativeWhenBothAre => "negative when both are",
                RemainderSign::NegativeWhenBothAreOrWraps => "negative when both are, or wraps",
            },
            "on_zero": zero_setting(on_zero),
            "fails": match fails {
                RemainderFails::Never => "never",
                RemainderFails::SmallestOverMinusOne => "on the smallest number over -1",
                RemainderFails::NullOnSmallestOverMinusOne => "NULL on the smallest number over -1",
            },
        }),
        Operation::Negate { value, past } => {
            json!({"value": decimal(value), "past": past_name(past)})
        }
        Operation::Absolute {
            value,
            result,
            past,
        } => json!({
            "value": decimal(value),
            "result": decimal(result),
            "past": past_name(past),
        }),
        Operation::WholeAbsolute { value, result } => {
            json!({"value": whole(value), "result": whole(result)})
        }
        Operation::FloatAbsolute(width) => json!({"value": float(width)}),
        Operation::SquareRoot(below_zero) => json!({
            "result": float(FloatWidth::Double),
            "below_zero": below_zero_name(below_zero),
        }),
        Operation::DecimalRoot {
            value,
            digits,
            below_zero,
        } => json!({
            "value": decimal(value),
            "keeps": match digits {
                RootDigits::Nine => "9",
                RootDigits::NineInBinary => "9, in binary",
                RootDigits::ByValue => "by value",
            },
            "below_zero": below_zero_name(below_zero),
        }),
        Operation::DecimalPower { value, exponent } => {
            json!({"value": decimal(value), "exponent": exponent})
        }
        Operation::Power(rules) => power_shape(rules),
        Operation::Maths(rules) => maths_shape(rules),
        Operation::ListLength { of, past, nulls } => json!({
            "result": float(FloatWidth::Double),
            "of": match of {
                LengthOf::Sizes => "sum of the sizes",
                LengthOf::Squares => "root of the sum of the squares",
                LengthOf::SquaresSum => "sum of the squares",
                LengthOf::Largest => "largest size",
            },
            "past": past_float(past),
            "list_nulls": list_nulls(nulls),
        }),
        Operation::ListProduct { empty, past, nulls } => json!({
            "result": float(FloatWidth::Double),
            "empty": match empty {
                EmptyProduct::Null => "NULL",
                EmptyProduct::Zero => "0",
            },
            "past": past_float(past),
            "list_nulls": list_nulls(nulls),
        }),
        Operation::Sign { value, result } => json!({
            "value": match value {
                SignOf::Exact(kind) => exact(kind),
                SignOf::Float { width, .. } => float(width),
            },
            "nan": match value {
                SignOf::Exact(_) => "none",
                SignOf::Float { nan: NanSign::Zero, .. } => "0",
                SignOf::Float { nan: NanSign::One, .. } => "1",
            },
            "result": match result {
                SignType::Exact(kind) => exact(kind),
                SignType::Double => float(FloatWidth::Double),
            },
        }),
        Operation::FloatSign { width, zero } => json!({
            "value": float(width),
            "zero": zero_name(zero),
            "result": float(FloatWidth::Double),
        }),
        Operation::Round {
            value,
            digits,
            rounding,
            result,
            past,
        } => json!({
            "value": decimal(value),
            "digits": digits,
            "rounding": rounding_name(rounding),
            "result": decimal(result),
            "past": past_rounding(past),
        }),
        Operation::RoundQuotient {
            digits,
            rounding,
            result,
        } => json!({
            "digits": digits,
            "rounding": rounding_name(rounding),
            "result": decimal(result),
        }),
        Operation::WholeArithmetic {
            operator: _,
            left,
            right,
            result,
            past,
        } => json!({
            "left": whole(left),
            "right": whole(right),
            "result": whole(result),
            "past": past_name(past),
        }),
        Operation::WholeNegate {
            value,
            result,
            past,
        } => json!({
            "value": whole(value),
            "result": whole(result),
            "past": past_name(past),
        }),
        Operation::WholeRound {
            value,
            digits,
            rounding,
            result,
            past,
        } => json!({
            "value": whole(value),
            "digits": digits,
            "rounding": rounding_name(rounding),
            "result": whole(result),
            "past": past_rounding(past),
        }),
        Operation::WholeToDecimal { value, result } => {
            json!({"value": whole(value), "result": decimal(result)})
        }
        Operation::FloatArithmetic {
            operator: _,
            width,
            past,
        } => json!({"result": float(width), "past": past_float(past)}),
        Operation::FloatDivide {
            width,
            on_zero,
            past,
        } => json!({
            "result": float(width),
            "on_zero": float_on_zero_name(on_zero),
            "past": past_float(past),
        }),
        Operation::FloatRemainder { rule, on_zero } => {
            let (width, rule, divisor, past) = match rule {
                FloatRemainderRule::Exact(width, FloatDivisor::Any) => {
                    (width, "exact", None, "never")
                }
                FloatRemainderRule::Exact(width, FloatDivisor::PowerOfTwo(exponent)) => {
                    (width, "exact", Some(exponent), "never")
                }
                FloatRemainderRule::Divided(past) => {
                    (FloatWidth::Double, "divided", None, past_float(past))
                }
                FloatRemainderRule::ExactPlusDivisor => (
                    FloatWidth::Double,
                    "exact, plus the divisor below zero",
                    None,
                    "never",
                ),
                FloatRemainderRule::DividedPlusSize(past) => (
                    FloatWidth::Double,
                    "divided, plus the divisor's size below zero",
                    None,
                    past_float(past),
                ),
            };
            json!({
                "result": float(width),
                "rule": rule,
                "divisor_exponent": divisor,
                "on_zero": match on_zero {
                    FloatOnZero::InfinityOrNan => "NaN",
                    other => float_on_zero_name(other),
                },
                "past": past,
            })
        }
        Operation::FloatNegate(width) => json!({"value": float(width)}),
        Operation::FloatCheck { width, is: _, null } => json!({
            "value": float(width),
            "null": match null {
                CheckedNull::Null => "NULL",
                CheckedNull::False => "false",
            },
        }),
        Operation::ToWhole {
            value,
            result,
            past,
            null,
        } => json!({
            "value": exact(value),
            "result": whole(result),
            "past": past_name(past),
            "null": cast_null(null),
        }),
        Operation::ToDecimal {
            value,
            result,
            null,
        } => json!({
            "value": exact(value),
            "result": decimal(result),
            "null": cast_null(null),
        }),
        Operation::WholeWithin(kind) => json!({"value": whole(kind)}),
        Operation::DecimalWithin { kind, .. } => json!({"value": decimal(kind)}),
        Operation::WholeReplace {
            value,
            replaced,
            with,
        } => json!({
            "value": whole(value),
            "result": whole(value),
            "replaced": replaced.to_string(),
            "with": with.to_string(),
        }),
        Operation::WholeDigits {
            value,
            base,
            below_zero,
            letters,
            whole_groups_of,
        } => json!({
            "value": whole(value),
            "base": base,
            "below_zero": match below_zero {
                DigitsBelowZero::MinusSign => json!("minus sign"),
                DigitsBelowZero::Bits(bits) => json!({"bits": bits}),
                DigitsBelowZero::Error => json!("error"),
                DigitsBelowZero::Null => json!("NULL"),
            },
            "letters": match letters {
                Letters::Capital => "capital",
                Letters::Small => "small",
            },
            "whole_groups_of": whole_groups_of,
        }),
        Operation::WholePower {
            base,
            value,
            result,
        } => json!({"value": whole(value), "base": base, "result": whole(result)}),
        Operation::CountBits {
            value,
            counted,
            result,
        } => json!({"value": whole(value), "counted": counted, "result": whole(result)}),
        Operation::Common {
            of: _,
            left,
            right,
            result,
            past,
            fails,
        } => json!({
            "left": whole(left),
            "right": whole(right),
            "result": whole(result),
            "past": past_name(past),
            "fails": match fails {
                CommonFails::Never => "never",
                CommonFails::ZeroAndLimits => "on zero and the type's limits",
            },
        }),
        Operation::Bucket {
            of,
            bounds: _,
            result,
        } => match of {
            BucketOf::Exact { number, bounds } => json!({
                "value": exact(number),
                "bounds": decimal(bounds),
                "result": whole(result),
            }),
            BucketOf::Double(nan) => json!({
                "value": float(FloatWidth::Double),
                "nan": match nan {
                    BucketNan::Null => "NULL",
                    BucketNan::Last => "the last bucket",
                },
                "result": whole(result),
            }),
        },
        Operation::TruthAsNumber(kind) => json!({"result": whole(kind)}),
        Operation::FloatReplace {
            width,
            replaces,
            worked_out,
        } => json!({
            "result": float(width),
            "replaces": match replaces {
                Replaces::Nan => "NaN",
                Replaces::NotFiniteOrNull => "NaN, infinity and NULL",
            },
            "worked_out": match worked_out {
                WorkedOut::WhenNeeded => "when needed",
                WorkedOut::Always => "always",
            },
        }),
        Operation::FloatRound {
            width,
            rounding,
            zero,
        } => json!({
            "result": float(width),
            "rounding": rounding_name(rounding),
            "zero": zero_name(zero),
        }),
        Operation::FloatToBigint { rounding, ends } => json!({
            "result": "int64",
            "rounding": rounding_name(rounding),
            "ends": match ends {
                BigintEnds::Possible => "possible",
                BigintEnds::Never => "never",
            },
        }),
        Operation::FloatToDecimal { result } => json!({ "result": decimal(result) }),
        Operation::FloatRoundDecimals {
            width,
            decimals,
            rounding,
            rule,
            zero,
        } => json!({
            "digits": decimals,
            "result": float(width),
            "rounding": rounding_name(rounding),
            "rule": decimals_rule(rule),
            "zero": zero_name(zero),
        }),
        Operation::FloatRoundTens {
            tens,
            rounding,
            rule,
            zero,
        } => json!({
            "digits": -i16::from(tens),
            "result": float(FloatWidth::Double),
            "rounding": rounding_name(rounding),
            "rule": decimals_rule(rule),
            "zero": zero_name(zero),
        }),
        Operation::ToFloat { value, width, rule } => json!({
            "value": match value {
                FloatSource::Exact(kind) => exact(kind),
                FloatSource::Single => float(FloatWidth::Single),
                FloatSource::Double => float(FloatWidth::Double),
            },
            "result": float(width),
            "rule": match rule {
                ToFloatRule::Nearest => "nearest",
                ToFloatRule::DigitsThenDivide => "digits, then divide",
                ToFloatRule::LongDigitsThenDivide => "digits to 64 bits, then divide",
            },
        }),
        Operation::Extreme {
            pick: _,
            nulls,
            value,
        } => {
            let nulls = match nulls {
                Nulls::Skipped => "skipped",
                Nulls::NullIfAny => "NULL if any",
                Nulls::NullIfFirst => "NULL if the first is",
                Nulls::NullIfSecond => "NULL if the second is",
            };
            match value {
                ExtremeOf::Exact {
                    left,
                    right,
                    result,
                } => json!({
                    "nulls": nulls,
                    "left": exact(left),
                    "right": exact(right),
                    "result": exact(result),
                }),
                ExtremeOf::Float { width, nan } => json!({
                    "nulls": nulls,
                    "nan": match nan {
                        NanBeside::Wins => "wins",
                        NanBeside::Skipped => "skipped",
                        NanBeside::First => "gives the first side",
                    },
                    "result": float(width),
                }),
            }
        }
        Operation::MayLoseZeroSign => json!({}),
        Operation::MayHideFailure(hides) => json!({
            "hides": match hides {
                Hides::BesideZeroOrNull => "beside zero or NULL",
                Hides::AfterNull => "after NULL",
                Hides::BesideNull => "beside NULL",
                Hides::BesideNullNotZero => "beside NULL, not beside zero",
            },
        }),
    }
}

fn constant(value: &Value) -> Json {
    match value {
        Value::Null => json!({"null": true}),
        Value::Boolean(boolean) => json!({"boolean": boolean}),
        Value::Integer(number) => json!({"integer": number.to_string()}),
        Value::Decimal(number) => {
            json!({"unscaled": number.unscaled.to_string(), "scale": number.scale})
        }
        Value::Double(number) => json!({"double": format!("{:e}", f64::from_bits(number.bits))}),
        Value::Text(text) => json!({"text": text}),
    }
}

fn rounding_name(rounding: Rounding) -> &'static str {
    match rounding {
        Rounding::HalfAwayFromZero => "half away from zero",
        Rounding::HalfToEven => "half to even",
        Rounding::TowardZero => "toward zero",
        Rounding::Down => "down",
        Rounding::Up => "up",
    }
}

fn zero_setting(on_zero: OnZero) -> &'static str {
    match on_zero {
        OnZero::Error => "error",
        OnZero::ErrorEvenIfDividendNull => "error even for NULL",
        OnZero::Null => "NULL",
        OnZero::NullOrTooLarge => "NULL, also when too large",
        OnZero::Zero => "zero",
        OnZero::ZeroEvenIfDivisorNull => "zero even for NULL",
        OnZero::ZeroOrTooLarge => "zero, also when too large",
    }
}

fn zero_name(zero: ZeroSign) -> &'static str {
    match zero {
        ZeroSign::Kept => "keeps its sign",
        ZeroSign::Dropped => "has no sign",
    }
}

fn past_name(past: PastType) -> &'static str {
    match past {
        PastType::Error => "error",
        PastType::Wraps => "wraps",
        PastType::Null => "NULL",
    }
}

fn past_rounding(past: PastRounding) -> &'static str {
    match past {
        PastRounding::Error => "error",
        PastRounding::Wraps => "wraps",
        PastRounding::WrapsBeforeCut => "wraps before digits are cut",
        PastRounding::MultipleBelow => "multiple below",
        PastRounding::Null => "NULL",
    }
}

fn list_nulls(nulls: ListNulls) -> &'static str {
    match nulls {
        ListNulls::Possible => "possible",
        ListNulls::Never => "never",
    }
}

fn float_on_zero_name(on_zero: FloatOnZero) -> &'static str {
    match on_zero {
        FloatOnZero::InfinityOrNan => "infinity or NaN",
        FloatOnZero::Error => "error",
        FloatOnZero::ErrorUnlessNan => "error unless NaN",
        FloatOnZero::Null => "NULL",
        FloatOnZero::Zero => "zero",
        FloatOnZero::ZeroEvenIfDivisorNull => "zero even for NULL",
    }
}

fn past_float(past: PastFloat) -> &'static str {
    match past {
        PastFloat::InfinityOrZero => "infinity or zero",
        PastFloat::ErrorOrZero => "error or zero",
        PastFloat::NullOrZero => "NULL or zero",
        PastFloat::Error => "error",
    }
}

/// A floating-point type: `float32` or `float64`.
fn float(width: FloatWidth) -> Json {
    json!(match width {
        FloatWidth::Single => "float32",
        FloatWidth::Double => "float64",
    })
}

/// A whole-number type, such as `int64` or `uint8`.
fn whole(kind: WholeType) -> Json {
    let sign = if kind.signed { "" } else { "u" };
    json!(format!("{sign}int{}", kind.bits))
}

/// An exact type, as `whole` or `decimal` writes it.
fn exact(kind: NumberType) -> Json {
    match kind {
        NumberType::Decimal(kind) => decimal(kind),
        NumberType::Whole(kind) => whole(kind),
    }
}

fn decimal(kind: DecimalType) -> Json {
    json!([kind.precision, kind.scale])
}

fn maths_shape(rules: MathsRules) -> Json {
    let mut shown = json!({
        "result": float(FloatWidth::Double),
        "past": past_float(rules.past),
        "measured_max_ulps": rules.measured_max_ulps,
    });
    let special = match rules.function {
        MathsFunction::LongSide
        | MathsFunction::Secant
        | MathsFunction::ErrorFunction
        | MathsFunction::ErrorFunctionRest
        | MathsFunction::PowerOfTwo => None,
        MathsFunction::Gamma(AtPole::Error) | MathsFunction::LogGamma(AtPole::Error) => {
            Some(("at_pole", "error"))
        }
        MathsFunction::Gamma(AtPole::Float) => Some(("at_pole", "infinity or NaN")),
        MathsFunction::LogGamma(AtPole::Float) => Some(("at_pole", "infinity")),
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Null) => {
            Some(("minus_one_and_below", "NULL"))
        }
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Float) => {
            Some(("minus_one_and_below", "minus infinity or NaN"))
        }
        MathsFunction::Cosecant(AtZero::Error) => Some(("at_zero", "error")),
        MathsFunction::Cosecant(AtZero::Infinity) => Some(("at_zero", "infinity")),
        MathsFunction::Cosecant(AtZero::Null) => Some(("at_zero", "NULL")),
    };
    if let (Some((name, rule)), Some(fields)) = (special, shown.as_object_mut()) {
        fields.insert(name.to_owned(), rule.into());
    }
    shown
}

const fn below_zero_name(rule: BelowZero) -> &'static str {
    match rule {
        BelowZero::Error => "error",
        BelowZero::Nan => "NaN",
        BelowZero::Null => "NULL",
    }
}

fn power_shape(rules: PowerRules) -> Json {
    let limit = |limit, infinite| match limit {
        PowerLimit::Error => "error",
        PowerLimit::Float => infinite,
        PowerLimit::Null => "NULL",
    };
    json!({
        "result": float(FloatWidth::Double),
        "zero_to_negative": limit(rules.zero_to_negative, "infinity"),
        "zero_to_minus_infinity": limit(rules.zero_to_minus_infinity, "infinity"),
        "negative_to_fraction": below_zero_name(rules.negative_to_fraction),
        "minus_infinity_to_fraction": limit(rules.minus_infinity_to_fraction, "infinity or zero"),
        "negative_to_nan": below_zero_name(rules.negative_to_nan),
        "one": match rules.one {
            OnePower::One => "1",
            OnePower::Nan => "NaN",
        },
        "past": past_float(rules.past),
        "measured_max_ulps": rules.measured_max_ulps,
        "measured_max_ulps_near_one": rules.measured_max_ulps_near_one,
    })
}

fn cast_null(null: CastNull) -> &'static str {
    match null {
        CastNull::Null => "NULL",
        CastNull::Error => "error",
        CastNull::NullOrError => "NULL or error",
    }
}

fn decimals_rule(rule: DecimalsRule) -> &'static str {
    match rule {
        DecimalsRule::Exact => "the exact number",
        DecimalsRule::ShortestText => "the shortest text",
        DecimalsRule::AnyText => "a text of the number",
        DecimalsRule::Product => "the product",
        DecimalsRule::NearestProduct => "the nearest product",
    }
}
