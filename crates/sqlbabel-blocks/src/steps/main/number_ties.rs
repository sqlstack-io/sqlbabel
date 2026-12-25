//! `number_ties`: operand values whose exact NUMBER product or quotient lies halfway between two values of the result's scale.

use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::steps::_helpers::number_values::number_text;

/// Rows of operand values of `types`, a pair of NUMBERs, whose exact result under step `id` (`snowflake.multiply` or `snowflake.divide`) is ±0.5 of the last digit of `result_scale`, so rounding half away from zero gives ±1 of that digit and rounding half to even gives 0; empty when no such row fits the operand types, or for another step.
pub fn number_ties(
    id: &str,
    types: &[SnowflakeType],
    result_scale: u8,
) -> Vec<Vec<Option<String>>> {
    let [
        SnowflakeType::Number {
            precision: p1,
            scale: s1,
        },
        SnowflakeType::Number {
            precision: p2,
            scale: s2,
        },
    ] = *types
    else {
        return Vec::new();
    };
    let (p1, s1, p2, s2, rs) = (
        i32::from(p1),
        i32::from(s1),
        i32::from(p2),
        i32::from(s2),
        i32::from(result_scale),
    );
    // Each pair of unscaled operand integers, before signs.
    let pair: Option<(u128, u128)> = match id {
        // a·b = 5·10^(s1+s2-rs-1): 5 and a power of ten, either way round.
        "snowflake.multiply" => {
            let e = s1 + s2 - rs - 1;
            if e < 0 {
                None
            } else if e < p2 {
                Some((5, 10_u128.pow(e as u32)))
            } else if e < p1 {
                Some((10_u128.pow(e as u32), 5))
            } else {
                None
            }
        }
        // a/b = 5·10^(s1-s2-rs-1): a = 10^(t+s1-s2-rs) over b = 2·10^t.
        "snowflake.divide" => (0..p2).find_map(|t| {
            let e = t + s1 - s2 - rs;
            (0..p1)
                .contains(&e)
                .then(|| (10_u128.pow(e as u32), 2 * 10_u128.pow(t as u32)))
        }),
        _ => None,
    };
    let Some((a, b)) = pair else {
        return Vec::new();
    };
    [(false, false), (true, false), (false, true), (true, true)]
        .into_iter()
        .map(|(minus_a, minus_b)| {
            vec![
                Some(number_text(a, minus_a, s1 as u8)),
                Some(number_text(b, minus_b, s2 as u8)),
            ]
        })
        .collect()
}
