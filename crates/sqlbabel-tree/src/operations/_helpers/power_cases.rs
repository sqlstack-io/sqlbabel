//! The cases a power is written with where a warehouse does not follow a rule itself.

use crate::operations::models::{BelowZero, PowerLimit, PowerRules};
use crate::writing::models::PowerWords;

/// Zero to a power below zero. Minus infinity comes first where it has a case of its own, because the other one may cover it.
pub(crate) fn zero_cases(rules: PowerRules, words: PowerWords) -> Option<Vec<Vec<&'static str>>> {
    let own = words.own;
    let (usual, last) = (rules.zero_to_negative, rules.zero_to_minus_infinity);
    let (condition, limit, infinity) = match (
        usual != own.zero_to_negative,
        last != own.zero_to_minus_infinity,
    ) {
        (false, false) => return Some(Vec::new()),
        (true, true) if usual != last => {
            let mut usual_only = rules;
            usual_only.zero_to_minus_infinity = own.zero_to_minus_infinity;
            let mut last_only = rules;
            last_only.zero_to_negative = own.zero_to_negative;
            let mut cases = zero_cases(last_only, words)?;
            cases.extend(zero_cases(usual_only, words)?);
            return Some(cases);
        }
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
        PowerLimit::Null => case.push(" THEN NULL"),
    }
    Some(vec![case])
}

/// A number below zero to a power that is not whole. Minus infinity comes first, so the case after it may leave it out.
pub(crate) fn fraction_cases(rules: PowerRules, words: PowerWords) -> Vec<Vec<&'static str>> {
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
pub(crate) fn below_zero(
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
        BelowZero::Null => case.push(" THEN NULL"),
    }
    case
}
