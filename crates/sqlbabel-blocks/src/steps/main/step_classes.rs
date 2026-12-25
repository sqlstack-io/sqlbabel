//! `step_classes`: a NUMBER step's type classes for one writer, computed from its lowerings over every tuple of its domain.

use std::collections::{BTreeMap, BTreeSet};

use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::steps::constants::NUMBER_DIGITS;
use crate::steps::main::class_key::class_key;
use crate::steps::main::class_members::class_members;
use crate::steps::models::{Step, StepTypes, TypeClass, TypeTuple, WidthThresholds};

/// The type classes of NUMBER step `step` for a writer whose lowering over operand types is `writer` and whose storage changes at `widths`, the writer's thresholds and DuckDB's together.
///
/// The domain is every tuple of NUMBER(p,s) operands, 1 ≤ p ≤ 38 and 0 ≤ s ≤ p, that the step's DuckDB lowering and the writer both accept; a tuple either refuses has no class, so no site of it is credited. Each tuple, its operands and then its result, falls in the class [`class_key`] gives it. Refuses a step of fixed types or a tuple whose result is not a NUMBER.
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
        let SnowflakeType::Number { precision, scale } = (step.result)(&types)? else {
            return Err(format!("{} of {operands:?} is not a NUMBER", step.id));
        };
        let mut tuple = operands;
        tuple.push((precision, scale));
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
    let types: Vec<(u8, u8)> = (1..=NUMBER_DIGITS)
        .flat_map(|precision| (0..=precision).map(move |scale| (precision, scale)))
        .collect();
    let mut all: Vec<TypeTuple> = vec![Vec::new()];
    for _ in 0..count {
        all = all
            .into_iter()
            .flat_map(|prefix| {
                types.iter().map(move |ty| {
                    let mut tuple = prefix.clone();
                    tuple.push(*ty);
                    tuple
                })
            })
            .collect();
    }
    all
}
