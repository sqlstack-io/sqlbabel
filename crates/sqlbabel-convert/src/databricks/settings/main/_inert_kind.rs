//! What value a setting that changes nothing on DuckDB takes.

use crate::databricks::conversion::models::InertValue;
use crate::databricks::settings::constants::INERT_SETTINGS;

/// What value the setting `named` takes, if it is one that changes nothing on DuckDB.
pub(in crate::databricks) fn inert_kind(named: &str) -> Option<InertValue> {
    INERT_SETTINGS
        .iter()
        .find(|(setting, _)| setting.eq_ignore_ascii_case(named))
        .map(|(_, kind)| *kind)
}
