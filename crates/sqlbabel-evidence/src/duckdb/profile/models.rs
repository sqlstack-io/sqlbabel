//! The DuckDB evidence profile.

use crate::cases::models::CaseDefinition;
use crate::dialects::types::EvidenceProfile;
use crate::duckdb::profile::_helpers::effect_scope::{effect_scope_problems, utility_query};

/// The shared profile's behaviour for every DuckDB case, with the scope of effect cases checked: each runs in a fresh in-memory DuckDB with external access off, and on BigQuery in the recorder's scratch dataset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DuckdbEvidence;

impl EvidenceProfile for DuckdbEvidence {
    fn standalone_query(&self, query: &str) -> bool {
        utility_query(query)
    }

    fn effect_problems(&self, label: &str, case: &CaseDefinition) -> Vec<String> {
        effect_scope_problems(label, case)
    }
}
