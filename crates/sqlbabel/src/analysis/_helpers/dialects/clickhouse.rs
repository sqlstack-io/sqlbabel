//! A case recorded on ClickHouse, converted by the ClickHouse rules or refused.

use std::collections::BTreeMap;

use sqlbabel_convert::clickhouse::analysis::main::analyze::analyze;
use sqlbabel_convert::clickhouse::conversion::models::Converted;
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::verify::models::Conversion;

use crate::analysis::constants::{
    CASE_SETUP_UNREPLAYED, CLICKHOUSE_CASE_EXTRAS, STATEMENT_REFUSAL,
};
use crate::analysis::main::refused_construct::refused_construct;

/// The ClickHouse names of the result column types of the case converted, `None` when it refuses.
pub(crate) fn clickhouse_source_types(case: &LoadedCase) -> Option<Vec<String>> {
    match analyze(&case.source_sql) {
        Ok(converted) => Some(column_type_names(&converted)),
        Err(_) => None,
    }
}

/// The ClickHouse names of a conversion's result columns.
fn column_type_names(converted: &Converted) -> Vec<String> {
    converted
        .columns
        .iter()
        .map(|(_, data_type)| data_type.name())
        .collect()
}

/// The case's one statement as DuckDB SQL, or why it refuses.
pub(crate) fn clickhouse_conversion(case: &LoadedCase) -> Conversion {
    let unsupported = match (
        case.setup.is_empty(),
        case.functions.is_empty() && case.overrides.is_empty(),
    ) {
        (false, _) => Some(CASE_SETUP_UNREPLAYED),
        (true, false) => Some(CLICKHOUSE_CASE_EXTRAS),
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
