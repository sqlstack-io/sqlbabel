//! `step_classes`: a NUMBER step's type classes for one writer, computed from its lowerings over every tuple of its domain.

use std::collections::{BTreeMap, BTreeSet};

use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::steps::_helpers::classes::class_key;
use crate::steps::_helpers::classes::class_members;
use crate::steps::constants::NUMBER_DIGITS;
use crate::steps::models::{Step, StepTypes, TypeClass, WidthThresholds};
use crate::steps::types::TypeTuple;

/// How a tuple holds a FLOAT result, which has no precision or scale.
const FLOAT_RESULT: (u8, u8) = (0, 0);

/// The type classes of NUMBER step `step` for a writer whose lowering over operand types is `writer` and whose storage changes at `widths`, the writer's thresholds and DuckDB's together. The domain is every tuple of NUMBER(p,s) operands, 1 ≤ p ≤ 38 and 0 ≤ s ≤ p, that the step's DuckDB lowering and the writer both accept; a tuple either refuses has no class, so no site of it is credited. Each tuple, its operands and then its result, falls in the class its key names: the step id, both lowerings' structure and the widths. A FLOAT result stands in a tuple as `(0, 0)`, having no precision or scale. Refuses a step of fixed types or a tuple whose result is neither a NUMBER nor a FLOAT.
pub fn step_classes(
    step: &Step,
    writer: &dyn Fn(&[SnowflakeType]) -> Option<String>,
    widths: &WidthThresholds,
) -> Result<Vec<TypeClass>, String> {
    if step.types != StepTypes::Numbers {
        return Err(format!("step {} has fixed types and one class", step.id));
    }
    let mut classes: BTreeMap<String, BTreeSet<TypeTuple>> = BTreeMap::new();
    for operands in tuples(step.operands.len()) {
        let types: Vec<SnowflakeType> = operands
            .iter()
            .map(|&(precision, scale)| SnowflakeType::Number { precision, scale })
            .collect();
        let Some(lowered) = writer(&types) else {
            continue;
        };
        let Some(key) = class_key(step, &types, &lowered, widths) else {
            continue;
        };
        let result = match (step.result)(&types)? {
            SnowflakeType::Number { precision, scale } => (precision, scale),
            SnowflakeType::Float => FLOAT_RESULT,
            _ => {
                return Err(format!(
                    "{} of {operands:?} is neither a NUMBER nor a FLOAT",
                    step.id
                ));
            }
        };
        let mut tuple = operands;
        tuple.push(result);
        classes.entry(key).or_default().insert(tuple);
    }
    Ok(classes
        .into_iter()
        .map(|(key, tuples)| TypeClass {
            members: class_members(&tuples, widths),
            key,
            tuples,
        })
        .collect())
}

/// Every tuple of `count` NUMBER(p,s) types, in order.
fn tuples(count: usize) -> Vec<TypeTuple> {
    let mut types: Vec<(u8, u8)> = Vec::new();
    for precision in 1..=NUMBER_DIGITS {
        for scale in 0..=precision {
            types.push((precision, scale));
        }
    }
    let mut all: Vec<TypeTuple> = vec![Vec::new()];
    for _ in 0..count {
        let mut longer: Vec<TypeTuple> = Vec::with_capacity(all.len() * types.len());
        for prefix in &all {
            for ty in &types {
                let mut tuple = prefix.clone();
                tuple.push(*ty);
                longer.push(tuple);
            }
        }
        all = longer;
    }
    all
}
