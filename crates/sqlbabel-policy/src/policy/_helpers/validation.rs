//! Policy rules beyond the schema.

use std::collections::BTreeSet;

use crate::policy::_helpers::type_patterns::{free_names, parse_type_pattern};
use crate::policy::constants::{
    ETC_UTC_ZONE, MAX_DIVERGENCE_FLOAT64_ULPS, SCHEMA_VERSION, SESSION_TIME_ZONE,
    TIMEZONE_PARAMETER, UTC_ZONE_SPELLINGS,
};
use crate::policy::models::{
    Divergence, DivergenceFailure, DuckdbTarget, EdgeCaseRequirement, EvidenceDialect,
    PatternArgument, Policy, SessionProfile, SessionValue, TypeEquality, TypePattern,
};

pub(crate) fn problems(policy: &Policy) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    if policy.duckdb_target != DuckdbTarget::Bigquery
        && policy.source_dialect != EvidenceDialect::Duckdb
    {
        found.push("duckdb_target requires source_dialect = \"duckdb\"".to_owned());
    }
    if policy.schema_version != SCHEMA_VERSION {
        found.push(format!(
            "schema_version is {}, but this build reads version {SCHEMA_VERSION}",
            policy.schema_version
        ));
    }
    found.extend(
        policy
            .comparator
            .type_equality
            .iter()
            .flat_map(equality_problems),
    );
    if policy.session_profiles.is_empty() {
        found.push("session_profiles declares no profile".to_owned());
    }
    found.extend(
        policy
            .session_profiles
            .iter()
            .flat_map(|(name, profile)| profile_problems(name, profile)),
    );
    found.extend(
        policy
            .edge_cases
            .iter()
            .flat_map(|(name, requirement)| edge_case_problems(name, requirement)),
    );
    found.extend(
        policy
            .divergences
            .iter()
            .flat_map(|(name, divergence)| divergence_problems(name, divergence)),
    );
    found.extend(unknown_expected(policy));
    found
}

/// Every case `expected_divergences` lists with a divergence the policy does not declare.
fn unknown_expected(policy: &Policy) -> Vec<String> {
    policy
        .expected_divergences
        .iter()
        .filter(|(_, id)| !policy.divergences.contains_key(*id))
        .map(|(case, id)| format!("expected_divergences: {case} names unknown divergence `{id}`"))
        .collect()
}

fn variables(pattern: &TypePattern) -> BTreeSet<&str> {
    pattern
        .arguments
        .iter()
        .filter_map(|argument| match argument {
            PatternArgument::Variable(name) => Some(name.as_str()),
            PatternArgument::Literal(_) | PatternArgument::Keyword(_) => None,
        })
        .collect()
}

fn equality_problems(equality: &TypeEquality) -> Vec<String> {
    let label = format!(
        "type_equality `{}` = `{}`",
        equality.snowflake, equality.duckdb
    );
    let mut found: Vec<String> = Vec::new();
    if equality.reason.trim().is_empty() {
        found.push(format!("{label} has no reason"));
    }
    match (
        parse_type_pattern(&equality.snowflake),
        parse_type_pattern(&equality.duckdb),
    ) {
        (Ok(snowflake), Ok(duckdb)) => {
            let bound = variables(&snowflake);
            let freed: BTreeSet<&str> = equality
                .free
                .keys()
                .flat_map(|key| free_names(key))
                .collect();
            let unbound: Vec<&str> = variables(&duckdb)
                .into_iter()
                .filter(|name| !bound.contains(name) && !freed.contains(name))
                .collect();
            found.extend(free_problems(
                equality,
                (&bound, &variables(&duckdb)),
                &label,
            ));
            if !unbound.is_empty() {
                found.push(format!(
                    "{label} uses parameters the Snowflake side does not bind: {}",
                    unbound.join(", ")
                ));
            }
            let named = variables(&duckdb);
            found.extend(
                equality
                    .wider
                    .iter()
                    .filter(|name| !bound.contains(name.as_str()) || !named.contains(name.as_str()))
                    .map(|name| {
                        format!("{label} lets `{name}` be wider, which both sides do not bind")
                    }),
            );
        }
        (snowflake, duckdb) => {
            found.extend(snowflake.err().map(|error| format!("{label}: {error}")));
            found.extend(duckdb.err().map(|error| format!("{label}: {error}")));
        }
    }
    found
}

/// Each `free` key naming anything but one or two DuckDB-side parameters the recorded side leaves unbound, or holding an empty range.
fn free_problems(
    equality: &TypeEquality,
    (bound, named): (&BTreeSet<&str>, &BTreeSet<&str>),
    label: &str,
) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for (key, [low, high]) in &equality.free {
        let names = free_names(key);
        if !matches!(names.as_slice(), [_] | [_, _])
            || names
                .iter()
                .any(|name| bound.contains(name) || !named.contains(name))
        {
            found.push(format!(
                "{label} frees `{key}`, which is not one or the difference of two parameters only the DuckDB side names"
            ));
        }
        if low > high {
            found.push(format!(
                "{label} frees `{key}` over the empty range [{low}, {high}]"
            ));
        }
    }
    found
}

fn profile_problems(name: &str, profile: &SessionProfile) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    if !is_kebab_name(name) {
        found.push(format!(
            "session profile `{name}` needs a lower-case kebab name"
        ));
    }
    if profile.description.trim().is_empty() {
        found.push(format!("session profile `{name}` has no description"));
    }
    if !UTC_ZONE_SPELLINGS.contains(&profile.duckdb_time_zone.as_str()) {
        found.push(format!(
            "session profile `{name}` needs duckdb_time_zone = \"{SESSION_TIME_ZONE}\" or \"{ETC_UTC_ZONE}\""
        ));
    }
    let time_zone = profile.snowflake.get(TIMEZONE_PARAMETER);
    if time_zone.or_else(|| profile.pinned.get(TIMEZONE_PARAMETER))
        != Some(&SessionValue::Text(SESSION_TIME_ZONE.to_owned()))
    {
        found.push(format!(
            "session profile `{name}` needs {TIMEZONE_PARAMETER} = \"{SESSION_TIME_ZONE}\""
        ));
    }
    found.extend(
        profile
            .snowflake
            .keys()
            .filter(|key| !is_parameter_name(key))
            .map(|key| format!("session profile `{name}` has an invalid parameter name `{key}`")),
    );
    found.extend(
        profile
            .fixture_schema
            .keys()
            .filter(|key| !is_parameter_name(key))
            .map(|key| {
                format!(
                    "session profile `{name}` has an invalid fixture-schema default name `{key}`"
                )
            }),
    );
    found.extend(
        profile
            .pinned
            .keys()
            .filter(|key| !is_parameter_name(key) || profile.snowflake.contains_key(*key))
            .map(|key| {
                format!(
                    "session profile `{name}` pins `{key}`, invalid or already a case parameter"
                )
            }),
    );
    found
}

fn edge_case_problems(name: &str, requirement: &EdgeCaseRequirement) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    if !is_kebab_name(name) {
        found.push(format!(
            "edge-case category `{name}` needs a lower-case kebab name"
        ));
    }
    if requirement.description.trim().is_empty() {
        found.push(format!("edge-case category `{name}` has no description"));
    }
    match (requirement.tagless, requirement.required.is_empty()) {
        (false, true) => found.push(format!("edge-case category `{name}` requires no input")),
        (true, false) => found.push(format!(
            "edge-case category `{name}` is tagless and cannot require an input"
        )),
        _ => {}
    }
    let unique: BTreeSet<&String> = requirement.required.iter().collect();
    if unique.len() != requirement.required.len() {
        found.push(format!(
            "edge-case category `{name}` repeats a required input"
        ));
    }
    found
}

fn divergence_problems(name: &str, divergence: &Divergence) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    if divergence.constructs.is_empty() {
        found.push(format!("divergence `{name}` names no construct"));
    }
    found.extend(
        divergence
            .constructs
            .iter()
            .filter(|construct| !is_construct_key(construct))
            .map(|construct| {
                format!("divergence `{name}` has an invalid construct key `{construct}`")
            }),
    );
    if divergence.reason.trim().is_empty() {
        found.push(format!("divergence `{name}` has no reason"));
    }
    if divergence.assumption && divergence.failure == DivergenceFailure::Loud {
        found.push(format!(
            "divergence `{name}` is an assumption, whose failure is a wrong value, so it cannot be loud"
        ));
    }
    if divergence.kept_under_strict && divergence.failure != DivergenceFailure::Loud {
        found.push(format!(
            "divergence `{name}` is kept under --strict, so its failure must be loud"
        ));
    }
    if divergence.float64_ulps > MAX_DIVERGENCE_FLOAT64_ULPS {
        found.push(format!(
            "divergence `{name}` lets floats differ by {} units in the last place; the most is \
             {MAX_DIVERGENCE_FLOAT64_ULPS}",
            divergence.float64_ulps
        ));
    }
    if !divergence.float64_family_ulps.is_empty() && divergence.float64_ulps > 0 {
        found.push(format!(
            "divergence `{name}` sets both a float limit and per-family limits; a case's family \
             decides its limit"
        ));
    }
    for (family, ulps) in &divergence.float64_family_ulps {
        if !is_kebab_name(family) {
            found.push(format!(
                "divergence `{name}` names the family `{family}`; families need lower-case kebab names"
            ));
        }
        if *ulps == 0 {
            found.push(format!(
                "divergence `{name}` gives the family `{family}` no float limit; leave it out so its \
                 cases compare exactly"
            ));
        }
    }
    if divergence.estimate && divergence.failure != DivergenceFailure::Value {
        found.push(format!(
            "divergence `{name}` is an estimate, whose failure is a different value"
        ));
    }
    if divergence.estimate
        && (divergence.float64_ulps > 0 || !divergence.float64_family_ulps.is_empty())
    {
        found.push(format!(
            "divergence `{name}` is an estimate, judged by its recorded bound, so it sets no float limit"
        ));
    }
    if (divergence.float64_ulps > 0 || !divergence.float64_family_ulps.is_empty())
        && divergence.failure == DivergenceFailure::Loud
    {
        found.push(format!(
            "divergence `{name}` lets floats differ, whose failure is a different value, so it \
             cannot be loud"
        ));
    }
    found
}

fn is_kebab_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        })
}

fn is_parameter_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|character| {
            character.is_ascii_uppercase() || character.is_ascii_digit() || character == '_'
        })
}

fn is_construct_key(key: &str) -> bool {
    const FAMILIES: [&str; 6] = ["node", "fn", "cast", "join", "clause", "syntax"];
    key.split_once(':')
        .is_some_and(|(family, name)| FAMILIES.contains(&family) && !name.is_empty())
}
