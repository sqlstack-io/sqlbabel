//! `bigquery_evidence`: the BigQuery evidence profile, for the registry and the importer.

use crate::bigquery::profile::models::BigqueryEvidence;

/// The BigQuery evidence profile.
pub fn bigquery_evidence() -> &'static BigqueryEvidence {
    &BigqueryEvidence
}
