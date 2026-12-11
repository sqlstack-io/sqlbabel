//! `matching_type_equality`: the declared equality that admits a pair of result types.

use std::collections::BTreeMap;

use crate::policy::_helpers::type_patterns::{free_value, parse_type_pattern};
use crate::policy::models::{PatternArgument, TypeEquality, TypePattern};

/// The first declared equality whose patterns match `snowflake` and `duckdb` with one binding.
pub fn matching_type_equality<'a>(
    equalities: &'a [TypeEquality],
    snowflake: &str,
    duckdb: &str,
) -> Option<&'a TypeEquality> {
    let (Ok(snowflake), Ok(duckdb)) = (parse_type_pattern(snowflake), parse_type_pattern(duckdb))
    else {
        return None;
    };
    equalities
        .iter()
        .find(|equality| admits(equality, &snowflake, &duckdb))
}

fn admits(equality: &TypeEquality, snowflake: &TypePattern, duckdb: &TypePattern) -> bool {
    let (Ok(snowflake_pattern), Ok(duckdb_pattern)) = (
        parse_type_pattern(&equality.snowflake),
        parse_type_pattern(&equality.duckdb),
    ) else {
        return false;
    };
    let Some(bindings) = bind(&snowflake_pattern, snowflake, (BTreeMap::new(), &[])) else {
        return false;
    };
    let Some(bindings) = bind(&duckdb_pattern, duckdb, (bindings, &equality.wider)) else {
        return false;
    };
    equality.free.iter().all(|(key, [low, high])| {
        free_value(key, &bindings).is_some_and(|value| (*low..=*high).contains(&value))
    })
}

/// `bindings` extended by `actual`'s arguments matched against `pattern`, a bound parameter equal to its binding or, when `wider` names it, at least as large.
fn bind(
    pattern: &TypePattern,
    actual: &TypePattern,
    (bindings, wider): (BTreeMap<String, i64>, &[String]),
) -> Option<BTreeMap<String, i64>> {
    if pattern.base != actual.base || pattern.arguments.len() != actual.arguments.len() {
        return None;
    }
    let mut bound = bindings;
    for (expected, found) in pattern.arguments.iter().zip(&actual.arguments) {
        let consistent = match (expected, found) {
            (PatternArgument::Literal(expected), PatternArgument::Literal(found)) => {
                expected == found
            }
            (PatternArgument::Keyword(expected), PatternArgument::Keyword(found)) => {
                expected == found
            }
            (PatternArgument::Variable(name), PatternArgument::Literal(found)) => {
                let binding = *bound.entry(name.clone()).or_insert(*found);
                match wider.contains(name) {
                    true => *found >= binding,
                    false => *found == binding,
                }
            }
            _ => false,
        };
        if !consistent {
            return None;
        }
    }
    Some(bound)
}
