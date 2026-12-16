//! The Snowflake evidence profile.

use std::sync::LazyLock;

use regex::Regex;

use crate::cases::models::{CaseDefinition, CatalogueKind, StateProbe};
use crate::constants::ERROR_TAG;
use crate::dialects::types::EvidenceProfile;
use crate::snowflake::profile::constants::{LOCAL_STATEMENTS, TABLES_PROBE};

/// Typed Arrow results, including both readings of each local state probe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnowflakeEvidence;

impl EvidenceProfile for SnowflakeEvidence {
    fn effect_problems(&self, label: &str, case: &CaseDefinition) -> Vec<String> {
        let Some(effect) = &case.effect else {
            return Vec::new();
        };
        static LOCAL: LazyLock<Result<Regex, regex::Error>> =
            LazyLock::new(|| Regex::new(LOCAL_STATEMENTS));
        let Ok(local) = &*LOCAL else {
            return vec![format!("{label}: invalid local statement grammar")];
        };
        let mut problems: Vec<String> = Vec::new();
        if effect.returning || case.setup.is_empty() {
            problems.push(format!(
                "{label}: Snowflake effects require setup and no returning rows"
            ));
        }
        if case.values == Some(false)
            || case.compile_error
            || case.tags.iter().any(|tag| tag == ERROR_TAG)
        {
            problems.push(format!(
                "{label}: Snowflake effects require successful row probes"
            ));
        }
        for sql in case.setup.iter().chain(&effect.statements) {
            if !local.is_match(sql) {
                problems.push(format!(
                    "{label}: `{sql}` is outside the local table and view grammar"
                ));
            }
        }
        for probe in &effect.state {
            if let Err(reason) = self.probe_sql(probe) {
                problems.push(format!("{label}: {reason}"));
            }
        }
        problems
    }

    fn probe_sql(&self, probe: &StateProbe) -> Result<String, String> {
        match (probe.catalogue, probe.table.as_deref()) {
            (None, Some(table)) if !table.contains('.') => {
                Ok(format!("SELECT * FROM {table} ORDER BY 1"))
            }
            (Some(CatalogueKind::Tables), None) => Ok(TABLES_PROBE.to_owned()),
            _ => Err(
                "Snowflake reads only local table rows or the schema's tables and views".to_owned(),
            ),
        }
    }
}
