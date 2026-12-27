//! The aggregate step over FLOAT values: a sum that every order of addition gives alike.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::floats::constants::{EXACT_FLOAT_SUM, PAIR_MOMENTS, PAIR_SUMS};
use crate::floats::main::exact_float_sum::exact_float_sum;
use crate::floats::main::pair_moments::pair_moments;
use crate::floats::main::pair_sums::pair_sums;
use crate::raises::main::raised::raised;
use crate::steps::models::{Discharge, Guard, Operand, OperandType, Property, Step, StepTypes};

const PAIR_ERROR: &str = "correlation_range#?: inexact pair moments";

/// `SUM(value)` over FLOAT values, exact in every order of addition.
pub(crate) const FLOAT_SUM: Step = Step {
    id: "snowflake.float_sum",
    meaning: "SUM(value) over FLOAT values: NULL for no non-NULL value, NaN when one is NaN, else the sum when every order of addition gives the same double; a sum whose value depends on the order of addition raises",
    operands: &[
        Operand {
            name: "value",
            ty: OperandType::Scalar("float"),
        },
        Operand {
            name: "over",
            ty: OperandType::Window,
        },
    ],
    block: EXACT_FLOAT_SUM,
    types: StepTypes::Fixed,
    lowering: float_sum,
    result: float_type,
    guards: &[Guard {
        name: "sum depending on the order of addition",
        raises: "float_sum_order#?: a FLOAT sum whose value depends on the order of addition",
        discharge: Discharge::Never,
    }],
    properties: &[Property::Deterministic],
};

/// CORR(y,x) over complete pairs, NULL for constant x or y.
pub(crate) const CORR: Step = Step {
    id: "snowflake.corr",
    meaning: "CORR(y,x) over complete pairs, NULL for constant x or y",
    lowering: |args, _, _| statistic("CORR", args),
    operands: &[
        Operand {
            name: "x",
            ty: OperandType::Scalar("float"),
        },
        Operand {
            name: "y",
            ty: OperandType::Scalar("float"),
        },
        Operand {
            name: "over",
            ty: OperandType::Window,
        },
    ],
    block: PAIR_MOMENTS,
    types: StepTypes::Fixed,
    result: float_type,
    guards: &[Guard {
        name: "complete pairs outside the exact quarter grid or magnitude bound",
        raises: PAIR_ERROR,
        discharge: Discharge::Never,
    }],
    properties: &[Property::Deterministic],
};

/// REGR_R2(y,x) over complete pairs, NULL for constant x and 1 for constant y otherwise.
pub(crate) const REGR_R2: Step = Step {
    id: "snowflake.regr_r2",
    meaning: "REGR_R2(y,x) over complete pairs, NULL for constant x and 1 for constant y otherwise",
    lowering: |args, _, _| statistic("REGR_R2", args),
    block: PAIR_MOMENTS,
    ..CORR
};

/// REGR_SLOPE(y,x) over complete pairs, NULL for constant x.
pub(crate) const REGR_SLOPE: Step = Step {
    id: "snowflake.regr_slope",
    meaning: "REGR_SLOPE(y,x) over complete pairs, NULL for constant x",
    lowering: |args, _, _| statistic("REGR_SLOPE", args),
    block: PAIR_MOMENTS,
    ..CORR
};

/// REGR_INTERCEPT(y,x) over complete pairs, NULL for constant x.
pub(crate) const REGR_INTERCEPT: Step = Step {
    id: "snowflake.regr_intercept",
    meaning: "REGR_INTERCEPT(y,x) over complete pairs, NULL for constant x",
    lowering: |args, _, _| statistic("REGR_INTERCEPT", args),
    block: PAIR_MOMENTS,
    ..CORR
};

/// REGR_SXX(y,x) over complete pairs, zero for one pair.
pub(crate) const REGR_SXX: Step = Step {
    id: "snowflake.regr_sxx",
    meaning: "REGR_SXX(y,x) over complete pairs, zero for one pair",
    lowering: |args, _, _| statistic("REGR_SXX", args),
    block: PAIR_MOMENTS,
    ..CORR
};

/// REGR_SXY(y,x) over complete pairs, zero for one pair.
pub(crate) const REGR_SXY: Step = Step {
    id: "snowflake.regr_sxy",
    meaning: "REGR_SXY(y,x) over complete pairs, zero for one pair",
    lowering: |args, _, _| statistic("REGR_SXY", args),
    block: PAIR_MOMENTS,
    ..CORR
};

/// REGR_SYY(y,x) over complete pairs, zero for one pair.
pub(crate) const REGR_SYY: Step = Step {
    id: "snowflake.regr_syy",
    meaning: "REGR_SYY(y,x) over complete pairs, zero for one pair",
    lowering: |args, _, _| statistic("REGR_SYY", args),
    block: PAIR_MOMENTS,
    ..CORR
};

/// COVAR_POP(y,x): population covariance, NULL for no pairs.
pub(crate) const COVAR_POP: Step = Step {
    id: "snowflake.covar_pop",
    meaning: "COVAR_POP(y,x) over complete pairs: population covariance, NULL for no pairs; order-dependent FLOAT sums raise",
    lowering: |args, _, log| summed("COVAR_POP", args, log),
    block: PAIR_SUMS,
    guards: FLOAT_SUM.guards,
    ..CORR
};

/// COVAR_SAMP(y,x): sample covariance, NULL for fewer than two pairs.
pub(crate) const COVAR_SAMP: Step = Step {
    id: "snowflake.covar_samp",
    meaning: "COVAR_SAMP(y,x) over complete pairs: sample covariance, NULL for fewer than two pairs; order-dependent FLOAT sums raise",
    lowering: |args, _, log| summed("COVAR_SAMP", args, log),
    block: PAIR_SUMS,
    guards: FLOAT_SUM.guards,
    ..CORR
};

/// REGR_AVGX(y,x): mean of x, NULL for no pairs.
pub(crate) const REGR_AVGX: Step = Step {
    id: "snowflake.regr_avgx",
    meaning: "REGR_AVGX(y,x) over complete pairs: mean of x, NULL for no pairs; order-dependent FLOAT sums raise",
    lowering: |args, _, log| summed("REGR_AVGX", args, log),
    block: PAIR_SUMS,
    guards: FLOAT_SUM.guards,
    ..CORR
};

/// REGR_AVGY(y,x): mean of y, NULL for no pairs.
pub(crate) const REGR_AVGY: Step = Step {
    id: "snowflake.regr_avgy",
    meaning: "REGR_AVGY(y,x) over complete pairs: mean of y, NULL for no pairs; order-dependent FLOAT sums raise",
    lowering: |args, _, log| summed("REGR_AVGY", args, log),
    block: PAIR_SUMS,
    guards: FLOAT_SUM.guards,
    ..CORR
};

fn summed(name: &str, operands: &[String], log: &ProvenanceLog) -> Result<String, String> {
    let [x, y, over] = operands else {
        return Err("a pair statistic takes two coordinates and a window".to_owned());
    };
    Ok(pair_sums(
        name,
        (x, y, over),
        ("DOUBLE", |a: &str, op, b: &str| format!("{a} {op} {b}")),
        |value| exact_float_sum(value, "", over, log),
    ))
}

fn statistic(name: &str, operands: &[String]) -> Result<String, String> {
    let [x, y, over] = operands else {
        return Err("a pair statistic takes two coordinates and a window".to_owned());
    };
    Ok(pair_moments(
        (x, None),
        (y, None),
        (name, over),
        &raised(PAIR_ERROR),
    ))
}

fn float_type(_: &[SnowflakeType]) -> Result<SnowflakeType, String> {
    Ok(SnowflakeType::Float)
}

/// The exact float sum of `value` with `over` after each aggregate.
fn float_sum(
    operands: &[String],
    _: &[SnowflakeType],
    log: &ProvenanceLog,
) -> Result<String, String> {
    let [value, over] = operands else {
        return Err("a FLOAT sum takes its value and its window".to_owned());
    };
    Ok(exact_float_sum(value, "", over, log))
}
