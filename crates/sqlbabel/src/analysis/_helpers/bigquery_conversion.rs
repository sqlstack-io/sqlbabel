//! A case recorded on BigQuery, converted by the BigQuery rules or refused.

use std::collections::BTreeMap;

use sqlbabel_convert::bigquery::analysis::main::analyze::analyze;
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::verify::models::Conversion;

use crate::analysis::constants::{BIGQUERY_CASE_EXTRAS, CASE_SETUP_UNREPLAYED, STATEMENT_REFUSAL};
use crate::analysis::main::refused_construct::refused_construct;
use crate::analysis::main::with_helpers::with_helpers;

/// The BigQuery names of the result column types of the case converted, `None` when it refuses.
pub(crate) fn bigquery_source_types(case: &LoadedCase) -> Option<Vec<String>> {
    let Ok(converted) = analyze(&case.source_sql) else {
        return None;
    };
    Some(
        converted
            .columns
            .iter()
            .map(|(_, data_type)| data_type.name().to_owned())
            .collect(),
    )
}

/// The case's one statement as DuckDB SQL, or why it refuses.
pub(crate) fn bigquery_conversion(case: &LoadedCase) -> Conversion {
    let unsupported = match (
        case.setup.is_empty(),
        case.functions.is_empty() && case.overrides.is_empty(),
    ) {
        (false, _) => Some(CASE_SETUP_UNREPLAYED),
        (true, false) => Some(BIGQUERY_CASE_EXTRAS),
        (true, true) => None,
    };
    if let Some(reason) = unsupported {
        return Conversion::Refused {
            reasons: vec![reason.to_owned()],
            constructs: vec![STATEMENT_REFUSAL.to_owned()],
        };
    }
    match analyze(&case.source_sql) {
        Ok(converted) => Conversion::Converted {
            setup: with_helpers(Vec::new(), &converted.sql),
            sql: converted.sql,
            provenance: Box::new(converted.provenance),
            raises: BTreeMap::new(),
            python: None,
        },
        Err(refusal) => Conversion::Refused {
            reasons: vec![format!("{}: {}", refusal.category, refusal.reason)],
            constructs: vec![refused_construct(&refusal)],
        },
    }
}
