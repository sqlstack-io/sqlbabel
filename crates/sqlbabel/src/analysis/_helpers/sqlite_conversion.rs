//! A case recorded on SQLite, converted by the SQLite rules or refused.

use std::collections::BTreeMap;

use sqlbabel_convert::sqlite::analysis::main::analyze::analyze;
use sqlbabel_convert::sqlite::conversion::models::Converted;
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::verify::models::Conversion;

use crate::analysis::constants::{CASE_SETUP_UNREPLAYED, SQLITE_CASE_EXTRAS, STATEMENT_REFUSAL};
use crate::analysis::main::refused_construct::refused_construct;

/// The SQLite storage class names of the result columns of the case converted, `None` when it refuses.
pub(crate) fn sqlite_source_types(case: &LoadedCase) -> Option<Vec<String>> {
    match analyze(&case.source_sql) {
        Ok(converted) => Some(column_type_names(&converted)),
        Err(_) => None,
    }
}

/// The SQLite storage class names of a conversion's result columns.
fn column_type_names(converted: &Converted) -> Vec<String> {
    converted
        .columns
        .iter()
        .map(|(_, class)| class.name().to_owned())
        .collect()
}

/// The case's one statement as DuckDB SQL, or why it refuses.
pub(crate) fn sqlite_conversion(case: &LoadedCase) -> Conversion {
    let unsupported = match (
        case.setup.is_empty(),
        case.functions.is_empty() && case.overrides.is_empty(),
    ) {
        (false, _) => Some(CASE_SETUP_UNREPLAYED),
        (true, false) => Some(SQLITE_CASE_EXTRAS),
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
            sql: converted.sql,
            setup: Vec::new(),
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
