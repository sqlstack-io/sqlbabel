//! The steps over NUMBER operands: exact `+`, `-`, `*` and `/`, and the cast to FLOAT.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::main::numeric_add_subtract::numeric_add_subtract;
use sqlbabel_semantics::snowflake::typing::main::numeric_divide::numeric_divide;
use sqlbabel_semantics::snowflake::typing::main::numeric_multiply::numeric_multiply;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::blocks::constants::{CAST, DECIMAL_ARITHMETIC, EXACT_DECIMAL_DIVIDE};
use crate::blocks::main::cast::cast;
use crate::blocks::main::decimal_arithmetic::decimal_arithmetic;
use crate::blocks::main::exact_decimal_divide::exact_decimal_divide;
use crate::blocks::models::Divisor;
use crate::steps::constants::NUMBER_DIGITS;
use crate::steps::main::sites::sites;
use crate::steps::models::{Discharge, Guard, Operand, OperandType, Property, Step, StepTypes};

const NUMBERS: &[Operand] = &[
    Operand {
        name: "left",
        ty: OperandType::Scalar("number"),
    },
    Operand {
        name: "right",
        ty: OperandType::Scalar("number"),
    },
];

const EXACT: &[Property] = &[Property::NullPropagating, Property::Deterministic];

/// The closed integer domains that can be checked exhaustively on each writer.
pub(crate) const ONE_DIGIT: Step = Step {
    id: "snowflake.one_digit",
    meaning: "Integer from -9 to 9 as NUMBER(1,0)",
    operands: &[Operand {
        name: "part",
        ty: OperandType::Scalar("integer"),
    }],
    block: CAST,
    types: StepTypes::Fixed,
    lowering: integer_cast::<1>,
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 1,
            scale: 0,
        })
    },
    guards: &[],
    properties: EXACT,
};
pub(crate) const TWO_DIGITS: Step = Step {
    id: "snowflake.two_digits",
    meaning: "Integer from -99 to 99 as NUMBER(2,0)",
    block: CAST,
    lowering: integer_cast::<2>,
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 2,
            scale: 0,
        })
    },
    ..ONE_DIGIT
};

/// `a + b` of two NUMBERs whose exact sum fits 38 digits.
pub(crate) const ADD: Step = Step {
    id: "snowflake.add",
    meaning: "a + b of NUMBER(p1,s1) and NUMBER(p2,s2): the exact sum as NUMBER(max(p1-s1,p2-s2)+1+max(s1,s2), max(s1,s2)), when that fits 38 digits",
    operands: NUMBERS,
    block: DECIMAL_ARITHMETIC,
    types: StepTypes::Numbers,
    lowering: add,
    result: sum_type,
    guards: &[],
    properties: EXACT,
};

/// `a - b` of two NUMBERs whose exact difference fits 38 digits.
pub(crate) const SUBTRACT: Step = Step {
    id: "snowflake.subtract",
    meaning: "a - b of NUMBER(p1,s1) and NUMBER(p2,s2): the exact difference as NUMBER(max(p1-s1,p2-s2)+1+max(s1,s2), max(s1,s2)), when that fits 38 digits",
    operands: NUMBERS,
    block: DECIMAL_ARITHMETIC,
    types: StepTypes::Numbers,
    lowering: subtract,
    result: sum_type,
    guards: &[],
    properties: EXACT,
};

/// `a * b` of two NUMBERs whose exact product fits 38 digits.
pub(crate) const MULTIPLY: Step = Step {
    id: "snowflake.multiply",
    meaning: "a * b of NUMBER(p1,s1) and NUMBER(p2,s2): the product at scale min(s1+s2, max(s1,s2,12)), rounded half away from zero, when the exact product fits 38 digits",
    operands: NUMBERS,
    block: DECIMAL_ARITHMETIC,
    types: StepTypes::Numbers,
    lowering: multiply,
    result: product_type,
    guards: &[],
    properties: EXACT,
};

/// `a / b` of two NUMBERs, exact at the quotient's scale.
pub(crate) const DIVIDE: Step = Step {
    id: "snowflake.divide",
    meaning: "a / b of NUMBER(p1,s1) and NUMBER(p2,s2): the quotient as NUMBER(p1-s1+s2+max(s1,min(s1+6,12)), max(s1,min(s1+6,12))), rounded half away from zero; a zero divisor raises",
    operands: NUMBERS,
    block: EXACT_DECIMAL_DIVIDE,
    types: StepTypes::Numbers,
    lowering: divide,
    result: quotient_type,
    guards: &[Guard {
        name: "zero divisor",
        raises: "sqlbabel:100051#?: Division by zero",
        discharge: Discharge::Literal {
            operand: 1,
            rule: "positive integer divisor",
            holds: positive_integer,
        },
    }],
    properties: EXACT,
};

/// `CAST(n AS FLOAT)` of a NUMBER: the nearest double.
pub(crate) const NUMBER_TO_FLOAT: Step = Step {
    id: "snowflake.number_to_float",
    meaning: "CAST(n AS FLOAT) of a NUMBER(p,s): the double nearest its exact value, a value halfway between two doubles to the even one",
    operands: &[Operand {
        name: "value",
        ty: OperandType::Scalar("number"),
    }],
    block: CAST,
    types: StepTypes::Numbers,
    lowering: to_float,
    result: float_result,
    guards: &[],
    properties: EXACT,
};

fn integer_cast<const P: u8>(
    args: &[String],
    _: &[SnowflakeType],
    log: &ProvenanceLog,
) -> Result<String, String> {
    let [value] = args else {
        return Err("an integer cast takes one operand".to_owned());
    };
    cast(
        value,
        SnowflakeType::Number {
            precision: P,
            scale: 0,
        },
        log,
    )
}

/// The cast of one NUMBER operand to FLOAT.
fn to_float(
    operands: &[String],
    types: &[SnowflakeType],
    log: &ProvenanceLog,
) -> Result<String, String> {
    match (operands, types) {
        ([value], [SnowflakeType::Number { .. }]) => cast(value, SnowflakeType::Float, log),
        _ => Err("the step takes one NUMBER operand".to_owned()),
    }
}

/// FLOAT, for one NUMBER operand.
fn float_result(types: &[SnowflakeType]) -> Result<SnowflakeType, String> {
    match types {
        [SnowflakeType::Number { .. }] => Ok(SnowflakeType::Float),
        _ => Err("the step takes one NUMBER operand".to_owned()),
    }
}

/// Each operand's precision and scale, for two NUMBER operands.
fn parts(types: &[SnowflakeType]) -> Result<[(u8, u8); 2], String> {
    match types {
        [
            SnowflakeType::Number {
                precision: p1,
                scale: s1,
            },
            SnowflakeType::Number {
                precision: p2,
                scale: s2,
            },
        ] => Ok([(*p1, *s1), (*p2, *s2)]),
        _ => Err("the step takes two NUMBER operands".to_owned()),
    }
}

fn sum_type(types: &[SnowflakeType]) -> Result<SnowflakeType, String> {
    parts(types)?;
    numeric_add_subtract(types[0], types[1], &ProvenanceLog::default())
}

fn product_type(types: &[SnowflakeType]) -> Result<SnowflakeType, String> {
    parts(types)?;
    numeric_multiply(types[0], types[1], &ProvenanceLog::default())
}

fn quotient_type(types: &[SnowflakeType]) -> Result<SnowflakeType, String> {
    parts(types)?;
    numeric_divide(types[0], types[1], &ProvenanceLog::default())
}

/// `+` or `-` through decimal_arithmetic, inside the step when the exact result fits 38 digits.
fn summed(
    operator: &str,
    (operands, types): (&[String], &[SnowflakeType]),
    log: &ProvenanceLog,
) -> Result<String, String> {
    let [(p1, s1), (p2, s2)] = parts(types)?;
    let digits = (p1 - s1).max(p2 - s2) + 1 + s1.max(s2);
    if digits > NUMBER_DIGITS {
        return Err(format!(
            "the exact result has {digits} digits, more than 38"
        ));
    }
    let result = sum_type(types)?;
    decimal_arithmetic(
        operator,
        [(&operands[0], s1), (&operands[1], s2)],
        result,
        log,
    )
}

fn add(
    operands: &[String],
    types: &[SnowflakeType],
    log: &ProvenanceLog,
) -> Result<String, String> {
    summed("+", (operands, types), log)
}

fn subtract(
    operands: &[String],
    types: &[SnowflakeType],
    log: &ProvenanceLog,
) -> Result<String, String> {
    summed("-", (operands, types), log)
}

/// `*` through decimal_arithmetic, inside the step when the exact product and its scale fit 38 digits.
fn multiply(
    operands: &[String],
    types: &[SnowflakeType],
    log: &ProvenanceLog,
) -> Result<String, String> {
    let [(p1, s1), (p2, s2)] = parts(types)?;
    let digits = (p1 - s1) + (p2 - s2) + s1 + s2;
    if digits > NUMBER_DIGITS {
        return Err(format!(
            "the exact product has {digits} digits, more than 38"
        ));
    }
    let result = product_type(types)?;
    decimal_arithmetic("*", [(&operands[0], s1), (&operands[1], s2)], result, log)
}

fn positive_integer(text: &str) -> bool {
    folded_digits(text).is_some()
}

fn folded_digits(text: &str) -> Option<&str> {
    let digits = text
        .strip_prefix("CAST('")
        .and_then(|s| s.strip_suffix("' AS HUGEINT)"))
        .unwrap_or(text);
    (digits.bytes().all(|b| b.is_ascii_digit()) && digits.parse::<u128>().is_ok_and(|n| n > 0))
        .then_some(digits)
}

/// The reader divides by the unscaled integer. A step call takes the original decimal instead.
pub(crate) fn restored_divisor(value: &str, ty: &str) -> Option<String> {
    let digits = folded_digits(value)?;
    let Ok(scale) = ty.strip_suffix(')')?.split_once(',')?.1.parse::<usize>() else {
        return None;
    };
    if scale == 0 || scale > usize::from(NUMBER_DIGITS) {
        return None;
    }
    let padded = format!("{digits:0>width$}", width = scale + 1);
    let (whole, fraction) = padded.split_at(padded.len() - scale);
    Some(format!("{whole}.{fraction}"))
}

/// Fold a positive literal divisor just as the reader does. Other operands keep the zero guard.
fn divide(
    operands: &[String],
    types: &[SnowflakeType],
    log: &ProvenanceLog,
) -> Result<String, String> {
    let [(p1, s1), (p2, s2)] = parts(types)?;
    let result = quotient_type(types)?;
    let (right, _) = sites(&operands[1], log)?;
    let divisor = match right.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        true => Divisor::Literal(&right),
        false => Divisor::Checked,
    };
    let (sql, guarded) = exact_decimal_divide(
        (&operands[0], p1, s1),
        (&operands[1], p2, s2),
        (result, false, divisor),
        log,
    )?;
    if guarded {
        return Err("the quotient needs a range guard".to_owned());
    }
    Ok(sql)
}
