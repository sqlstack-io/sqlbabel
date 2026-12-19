//! `case_comparator`: the comparison rules for a conversion and its case family.

use std::borrow::Cow;

use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::constants::{
    CLOCK_PRECISION, INTERVAL_RESULT, NANOSECOND_TRUNCATION, SIGNED_INTEGER_RESULT,
};
use sqlbabel_policy::policy::models::{ComparatorPolicy, DuckdbTarget, Policy, TypeEquality};

use crate::cases::models::LoadedCase;
use crate::verify::_helpers::judge::relied_comparator;

/// Reverse replay uses the same column and family limits as forward replay.
pub(crate) fn case_comparator<'policy>(
    policy: &'policy Policy,
    provenance: &Provenance,
    case: &LoadedCase,
) -> Cow<'policy, ComparatorPolicy> {
    let mut comparator = relied_comparator(policy, provenance, case.family.as_deref());
    for (difference, target, source) in [
        (CLOCK_PRECISION, "TIMESTAMP_NTZ", "TIMESTAMP_S"),
        (CLOCK_PRECISION, "TIMESTAMP_NTZ", "TIMESTAMP_MS"),
        (NANOSECOND_TRUNCATION, "TIMESTAMP_NTZ", "TIMESTAMP_NS"),
        (NANOSECOND_TRUNCATION, "TIME(6)", "TIME_NS"),
    ] {
        if policy.duckdb_target == DuckdbTarget::Databricks
            && policy.divergences.contains_key(difference)
            && provenance.divergences.contains_key(difference)
        {
            comparator.to_mut().type_equality.push(TypeEquality {
                snowflake: target.to_owned(),
                duckdb: source.to_owned(),
                reason: "Compare the direct clock result at the declared output precision."
                    .to_owned(),
                wider: Vec::new(),
                free: Default::default(),
            });
        }
    }
    if policy.duckdb_target == DuckdbTarget::Databricks
        && policy.divergences.contains_key(INTERVAL_RESULT)
        && provenance.divergences.contains_key(INTERVAL_RESULT)
    {
        for target in ["INTERVAL YEAR TO MONTH", "INTERVAL DAY TO SECOND"] {
            comparator.to_mut().type_equality.push(TypeEquality {
                snowflake: target.to_owned(),
                duckdb: "INTERVAL".to_owned(),
                reason: "Compare months, days and microseconds separately.".to_owned(),
                wider: Vec::new(),
                free: Default::default(),
            });
        }
    }
    if policy.duckdb_target == DuckdbTarget::Databricks
        && policy.divergences.contains_key(SIGNED_INTEGER_RESULT)
        && let Some(constructs) = provenance.divergences.get(SIGNED_INTEGER_RESULT)
    {
        let (target, sources): (&str, &[&str]) =
            if constructs.contains("node:cast") || constructs.contains("node:try_cast") {
                (
                    "DECIMAL(38,0)",
                    &[
                        "UTINYINT",
                        "USMALLINT",
                        "UINTEGER",
                        "UBIGINT",
                        "UHUGEINT",
                        "BIGNUM",
                    ],
                )
            } else if constructs.contains("fn:enum_code") {
                ("SMALLINT", &["UTINYINT"])
            } else if constructs.contains("fn:uuid_extract_version")
                || constructs.contains("fn:regr_count")
            {
                ("BIGINT", &["UINTEGER"])
            } else if constructs.contains("fn:md5_number_upper")
                || constructs.contains("fn:md5_number_lower")
            {
                ("DECIMAL(38,0)", &["UBIGINT"])
            } else {
                ("BIGINT", &["UBIGINT"])
            };
        for source in sources {
            comparator.to_mut().type_equality.push(TypeEquality {
                snowflake: target.to_owned(),
                duckdb: (*source).to_owned(),
                reason: "The direct integer result fits exactly in the signed target type."
                    .to_owned(),
                wider: Vec::new(),
                free: Default::default(),
            });
        }
    }
    comparator
}
