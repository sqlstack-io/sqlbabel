//! `builtin_failure_modes`: the failure modes each built-in rule declares.

use sqlbabel_convert::bigquery::conversion::constants::FAILURE_MODES as BIGQUERY_FAILURE_MODES;
use sqlbabel_convert::clickhouse::conversion::constants::FAILURE_MODES as CLICKHOUSE_FAILURE_MODES;
use sqlbabel_convert::databricks::conversion::constants::FAILURE_MODES;
use sqlbabel_convert::postgres::conversion::constants::FAILURE_MODES as POSTGRES_FAILURE_MODES;
use sqlbabel_convert::snowflake::catalogue::constants::RULES;
use sqlbabel_convert::sqlite::conversion::constants::FAILURE_MODES as SQLITE_FAILURE_MODES;
use sqlbabel_evidence::verify::types::FailureModes;

/// For each rule declaring failure modes, those modes.
pub fn builtin_failure_modes() -> FailureModes {
    RULES
        .iter()
        .filter(|rule| !rule.failures.is_empty())
        .map(|rule| (rule.id.to_owned(), rule.failures.to_vec()))
        .chain(
            FAILURE_MODES
                .iter()
                .map(|(rule, failures)| ((*rule).to_owned(), failures.to_vec())),
        )
        .chain(
            POSTGRES_FAILURE_MODES
                .iter()
                .map(|(rule, failures)| ((*rule).to_owned(), failures.to_vec())),
        )
        .chain(
            CLICKHOUSE_FAILURE_MODES
                .iter()
                .map(|(rule, failures)| ((*rule).to_owned(), failures.to_vec())),
        )
        .chain(
            SQLITE_FAILURE_MODES
                .iter()
                .map(|(rule, failures)| ((*rule).to_owned(), failures.to_vec())),
        )
        .chain(
            BIGQUERY_FAILURE_MODES
                .iter()
                .map(|(rule, failures)| ((*rule).to_owned(), failures.to_vec())),
        )
        .collect()
}
