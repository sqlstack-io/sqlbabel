//! `power_sql`: a power, written with a warehouse's own function and a case for each rule it does not follow.

use crate::operations::_helpers::power_cases::{below_zero, fraction_cases, zero_cases};
use crate::operations::models::{OnePower, PastFloat, PowerLimit, PowerRules};
use crate::writing::models::{Piece, PowerWords};

/// `words.power`, after a case for each of `rules` that is not the warehouse's own. An infinity made from two finite numbers can be NULL instead, which covers 0 to a power below zero. In `words`, `#` is the base and `@` the exponent. `None` where the warehouse has no words for a rule.
pub fn power_sql(rules: PowerRules, words: PowerWords) -> Option<Vec<Piece>> {
    let mut rules = rules;
    let is_null_past =
        rules.past == PastFloat::NullOrZero && words.own.past == PastFloat::InfinityOrZero;
    if rules.past != words.own.past && !is_null_past {
        return None;
    }
    if is_null_past
        && rules.zero_to_negative == PowerLimit::Null
        && words.own.zero_to_negative == PowerLimit::Float
    {
        rules.zero_to_negative = PowerLimit::Float;
    }
    let mut cases = zero_cases(rules, words)?;
    cases.extend(fraction_cases(rules, words));
    if rules.negative_to_nan != words.own.negative_to_nan {
        cases.push(below_zero(
            vec!["# < 0 AND ", words.is_nan],
            rules.negative_to_nan,
            words,
        ));
    }
    if rules.one != words.own.one {
        let answer = match rules.one {
            OnePower::One => "1",
            OnePower::Nan => words.nan,
        };
        cases.push(vec![
            "# = 1 AND ",
            words.is_nan,
            " OR ABS(#) = 1 AND ABS(@) = ",
            words.infinity,
            " THEN ",
            answer,
        ]);
    }
    if is_null_past {
        cases.push(vec![
            "ABS(",
            words.power,
            ") = ",
            words.infinity,
            " AND ABS(#) < ",
            words.infinity,
            " AND ABS(@) < ",
            words.infinity,
            " THEN NULL",
        ]);
    }
    if cases.is_empty() {
        return Some(pieces(words.power));
    }
    let mut sql = vec![Piece::Sql("CASE")];
    for case in cases {
        sql.push(Piece::Sql(" WHEN "));
        sql.extend(case.into_iter().flat_map(pieces));
    }
    sql.push(Piece::Sql(" ELSE "));
    sql.extend(pieces(words.power));
    sql.push(Piece::Sql(" END"));
    Some(sql)
}

/// `text` with the base in place of each `#` and the exponent in place of each `@`.
fn pieces(text: &'static str) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    for (position, part) in text.split('#').enumerate() {
        if position > 0 {
            pieces.push(Piece::Operand(0));
        }
        for (position, part) in part.split('@').enumerate() {
            if position > 0 {
                pieces.push(Piece::Operand(1));
            }
            if !part.is_empty() {
                pieces.push(Piece::Sql(part));
            }
        }
    }
    pieces
}
