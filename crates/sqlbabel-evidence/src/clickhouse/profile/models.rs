//! The ClickHouse evidence profile.

use sqlbabel_compare::comparison::models::RecordedResult;
use sqlbabel_compare::values::models::ResultSet;

use crate::cases::models::{CaseDefinition, Spelling, StateProbe};
use crate::clickhouse::profile::_helpers::cells::{hex_bytes, text_result};
use crate::clickhouse::profile::_helpers::effects::{local_statement, probe_sql};
use crate::clickhouse::profile::_helpers::failures::clickhouse_kind;
use crate::clickhouse::profile::_helpers::source_sql::values_source_sql;
use crate::clickhouse::profile::_helpers::type_names::canonical_type;
use crate::clickhouse::profile::constants::NOTHING_TYPE;
use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::results::models::{RecordedFailure, ResultMetadata};
use crate::reverse::types::ReverseTarget;
use sqlbabel_diagnostics::failures::models::ErrorKind;
use sqlbabel_policy::policy::models::EvidenceDialect;

/// Input rows as one `values()` table function with the declared column types; results stored as ClickHouse's text cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClickHouseEvidence;

impl ReverseTarget for ClickHouseEvidence {
    fn dialect(&self) -> EvidenceDialect {
        EvidenceDialect::ClickHouse
    }

    fn key_format(&self) -> &'static str {
        "sqlbabel-reverse/clickhouse/1"
    }

    /// ClickHouse's JSON output writes a String's bytes as text, so the `binary` columns are recorded as their uppercase hex, the sorted projection kept in order around it.
    fn script(&self, setup: &[String], sql: String, binary: &[String]) -> Option<String> {
        if !setup.is_empty() {
            return None;
        }
        if binary.is_empty() {
            return Some(sql);
        }
        let replaced: Vec<String> = binary
            .iter()
            .map(|name| {
                let quoted = format!("`{}`", name.replace('`', "``"));
                format!("hex({quoted}) AS {quoted}")
            })
            .collect();
        Some(format!(
            "SELECT * REPLACE ({}) FROM ({sql}) AS `recorded`",
            replaced.join(", ")
        ))
    }

    fn decode_rows(
        &self,
        result: RecordedResult,
        binary: &[String],
    ) -> Result<RecordedResult, String> {
        hex_bytes(result, binary)
    }
}

impl ClickHouseEvidence {
    /// A result column's type as stored: the server's name read as the profile and the policy read it, `Nullable(Decimal(9, 2))` as `DECIMAL(9,2)`, which a conversion's claimed types name.
    pub(crate) fn stored_type_name(&self, server_name: &str) -> String {
        canonical_type(server_name)
    }
}

impl EvidenceProfile for ClickHouseEvidence {
    fn effect_problems(&self, label: &str, case: &CaseDefinition) -> Vec<String> {
        let Some(effect) = &case.effect else {
            return Vec::new();
        };
        let mut problems: Vec<String> = Vec::new();
        if effect.returning {
            problems.push(format!(
                "{label}: ClickHouse effect receipts keep no returned rows"
            ));
        }
        for sql in case.setup.iter().chain(&effect.statements) {
            if !local_statement(sql) {
                problems.push(format!(
                    "{label}: `{sql}` is outside the local ClickHouse effect scope"
                ));
            }
        }
        for probe in &effect.state {
            if let Err(reason) = probe_sql(probe) {
                problems.push(format!("{label}: {reason}"));
            }
        }
        problems
    }

    fn probe_sql(&self, probe: &StateProbe) -> Result<String, String> {
        probe_sql(probe)
    }

    fn source_sql(&self, case: &CaseDefinition, spelling: Spelling) -> Option<String> {
        Some(values_source_sql(case, spelling))
    }

    fn records_rows_alone(&self) -> bool {
        false
    }

    fn recorded_result(
        &self,
        metadata: &ResultMetadata,
        rows: &ResultSet,
    ) -> Option<Result<RecordedResult, EvidenceError>> {
        Some(text_result(metadata, rows))
    }

    fn failure_kind(&self, failure: &RecordedFailure) -> Option<Option<ErrorKind>> {
        Some(clickhouse_kind(failure))
    }

    fn untyped_nulls(&self, rows: &RecordedResult, index: usize) -> bool {
        rows.columns
            .get(index)
            .is_some_and(|column| column.snowflake_type == NOTHING_TYPE)
    }
}
