//! `power_sql`: a power, written with a warehouse's own function and a case for each rule it does not follow.

use crate::operations::models::{BelowZero, OnePower, PowerLimit, PowerRules};
use crate::writing::models::{Piece, PowerWords};

/// `words.power`, after a case for each of `rules` that is not the warehouse's own. In `words`, `#` is the base and `@` the exponent. `None` where the warehouse has no words for a rule.
pub fn power_sql(rules: PowerRules, words: PowerWords) -> Option<Vec<Piece>> {
    if rules.past != words.own.past {
        return None;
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

/// Zero to a power below zero.
fn zero_cases(rules: PowerRules, words: PowerWords) -> Option<Vec<Vec<&'static str>>> {
    let own = words.own;
    let (usual, last) = (rules.zero_to_negative, rules.zero_to_minus_infinity);
    let (condition, limit, infinity) = match (
        usual != own.zero_to_negative,
        last != own.zero_to_minus_infinity,
    ) {
        (false, false) => return Some(Vec::new()),
        (true, true) if usual != last => return None,
        (true, _) if usual == last => (vec!["# = 0 AND @ < 0"], usual, words.signed_infinity),
        (true, _) => (
            vec!["# = 0 AND @ < 0 AND @ > ", words.minus_infinity],
            usual,
            words.signed_infinity,
        ),
        (false, true) => (
            vec!["# = 0 AND @ = ", words.minus_infinity],
            last,
            Some(words.infinity),
        ),
    };
    let mut case = condition;
    match limit {
        PowerLimit::Error => {
            case.insert(0, words.zero_fails.0);
            case.push(words.zero_fails.1);
        }
        PowerLimit::Float => case.extend([" THEN ", infinity?]),
    }
    Some(vec![case])
}

/// A number below zero to a power that is not whole. Minus infinity comes first, so the case after it may leave it out.
fn fraction_cases(rules: PowerRules, words: PowerWords) -> Vec<Vec<&'static str>> {
    let own = words.own;
    let mut cases: Vec<Vec<&'static str>> = Vec::new();
    let usual = rules.negative_to_fraction != own.negative_to_fraction;
    let last = rules.minus_infinity_to_fraction != own.minus_infinity_to_fraction;
    let fails_for_both = rules.negative_to_fraction == BelowZero::Error
        && rules.minus_infinity_to_fraction == PowerLimit::Error;
    if last && !(usual && fails_for_both) {
        let mut case = vec!["# = ", words.minus_infinity, " AND ", words.is_fraction];
        if rules.minus_infinity_to_fraction == PowerLimit::Float {
            case.extend([" THEN ", words.power_of_size]);
            cases.push(case);
        } else {
            cases.push(below_zero(case, BelowZero::Error, words));
        }
    }
    if usual {
        let mut case = vec!["# < 0 AND "];
        if !last {
            case.extend(["# > ", words.minus_infinity, " AND "]);
        }
        case.push(words.is_fraction);
        cases.push(below_zero(case, rules.negative_to_fraction, words));
    }
    cases
}

/// `condition`, and what `rule` makes of it.
fn below_zero(
    condition: Vec<&'static str>,
    rule: BelowZero,
    words: PowerWords,
) -> Vec<&'static str> {
    let mut case = condition;
    match rule {
        BelowZero::Error => {
            case.insert(0, words.negative_fails.0);
            case.push(words.negative_fails.1);
        }
        BelowZero::Nan => case.extend([" THEN ", words.nan]),
    }
    case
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
