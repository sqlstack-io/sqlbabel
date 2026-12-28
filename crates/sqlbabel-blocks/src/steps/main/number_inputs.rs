//! `number_inputs`: the generated inputs and guard rows of one member of a NUMBER step's type class.

use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::steps::_helpers::proofs::number_values::{double_ties, number_text, operand_values};
use crate::steps::main::number_ties::number_ties;
use crate::steps::models::{NumberInputs, Step};

/// The inputs a proof of NUMBER step `step` over operand `types` runs. One operand: each of its values ([`operand_values`]), NULL, and for a FLOAT result the values a cast to the nearest double ties on ([`double_ties`]). Two operands: every pair of each operand's values ([`operand_values`]), each operand NULL against the other's, and the [`number_ties`] at `result_scale`. A step with a guard takes no zero divisor among them: its guard rows fire it on zero divisors and miss it on the least unit, one row each.
pub fn number_inputs(step: &Step, types: &[SnowflakeType], result_scale: u8) -> NumberInputs {
    let values: Vec<Vec<String>> = types
        .iter()
        .map(|ty| match *ty {
            SnowflakeType::Number { precision, scale } => operand_values(precision, scale),
            _ => Vec::new(),
        })
        .collect();
    if let ([only], [SnowflakeType::Number { precision, scale }]) = (values.as_slice(), types) {
        let mut rows: Vec<Vec<Option<String>>> =
            only.iter().map(|value| vec![Some(value.clone())]).collect();
        rows.push(vec![None]);
        if (step.result)(types) == Ok(SnowflakeType::Float) {
            rows.extend(
                double_ties(*precision, *scale)
                    .into_iter()
                    .map(|t| vec![Some(t)]),
            );
        }
        return NumberInputs {
            rows,
            guard_rows: Vec::new(),
        };
    }
    let [left, right] = values.as_slice() else {
        return NumberInputs::default();
    };
    let guarded = step.guards.first().map(|guard| guard.name);
    let zero = |text: &str| {
        text.trim_start_matches('-')
            .chars()
            .all(|c| c == '0' || c == '.')
    };
    let divisors: Vec<&String> = right
        .iter()
        .filter(|value| guarded.is_none() || !zero(value))
        .collect();
    let mut rows: Vec<Vec<Option<String>>> = Vec::new();
    for a in left {
        for b in &divisors {
            rows.push(vec![Some(a.clone()), Some((*b).clone())]);
        }
        rows.push(vec![Some(a.clone()), None]);
    }
    for b in &divisors {
        rows.push(vec![None, Some((*b).clone())]);
    }
    rows.push(vec![None, None]);
    rows.extend(number_ties(step.id, types, result_scale));
    let guard_rows = match (guarded, types.get(1)) {
        (Some(name), Some(SnowflakeType::Number { scale, .. })) => {
            let nought = number_text(0, false, *scale);
            let mut fired: Vec<(Option<&'static str>, Vec<Option<String>>)> = left
                .iter()
                .filter(|value| !zero(value))
                .take(2)
                .map(|value| (Some(name), vec![Some(value.clone()), Some(nought.clone())]))
                .collect();
            fired.push((
                None,
                vec![left.get(1).cloned(), Some(number_text(1, false, *scale))],
            ));
            fired
        }
        _ => Vec::new(),
    };
    NumberInputs { rows, guard_rows }
}
