//! The ClickHouse evidence profile.

use sqlbabel_compare::comparison::models::RecordedResult;
use sqlbabel_compare::values::models::ResultSet;

use crate::cases::models::{CaseDefinition, Spelling};
use crate::clickhouse::profile::_helpers::cells::text_result;
use crate::clickhouse::profile::_helpers::failures::clickhouse_kind;
use crate::clickhouse::profile::_helpers::source_sql::values_source_sql;
use crate::clickhouse::profile::constants::NOTHING_TYPE;
use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::results::models::{RecordedFailure, ResultMetadata};
use sqlbabel_diagnostics::failures::models::ErrorKind;

/// Input rows as one `values()` table function with the declared column types; results stored as ClickHouse's text cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClickHouseEvidence;

impl EvidenceProfile for ClickHouseEvidence {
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
