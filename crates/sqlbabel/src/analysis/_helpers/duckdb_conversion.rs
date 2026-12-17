//! A DuckDB case, converted by the DuckDB rules or refused.

use std::collections::BTreeMap;

use sqlbabel_convert::duckdb::analysis::main::analyze::analyze;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use sqlbabel_convert::duckdb::analysis::main::analyze_effect::analyze_effect;
use sqlbabel_convert::duckdb::conversion::models::DuckdbOptions;
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::verify::models::{Conversion, EffectConversion};
use sqlbabel_policy::policy::models::DuckdbTarget;

use crate::analysis::constants::{CASE_SETUP_UNREPLAYED, DUCKDB_CASE_EXTRAS, STATEMENT_REFUSAL};
use crate::analysis::main::refused_construct::refused_construct;

/// The case's one statement as target SQL, or why it refuses.
pub(crate) fn duckdb_conversion(case: &LoadedCase, target: DuckdbTarget) -> Conversion {
    let unsupported = match (
        case.setup.is_empty(),
        case.functions.is_empty() && case.overrides.is_empty(),
    ) {
        (false, _) => Some(CASE_SETUP_UNREPLAYED),
        (true, false) => Some(DUCKDB_CASE_EXTRAS),
        (true, true) => None,
    };
    if let Some(reason) = unsupported {
        return Conversion::Refused {
            reasons: vec![reason.to_owned()],
            constructs: vec![STATEMENT_REFUSAL.to_owned()],
        };
    }
    let converted = match target {
        DuckdbTarget::Bigquery => analyze(&case.source_sql, DuckdbOptions::default()),
        DuckdbTarget::Databricks => analyze_databricks(&case.source_sql),
    };
    match converted {
        Ok(converted) => Conversion::Converted {
            sql: converted.sql,
            setup: converted.setup,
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

/// An effect case's setup, statements and table probes as BigQuery SQL over the scratch datasets, or why it refuses.
pub(crate) fn duckdb_effect_conversion(case: &LoadedCase) -> EffectConversion {
    let refused = |construct: String, reason: String| EffectConversion::Refused {
        reasons: vec![reason],
        constructs: vec![construct],
    };
    let Some(effect) = &case.effect else {
        return refused(
            STATEMENT_REFUSAL.to_owned(),
            "the case runs no effect".to_owned(),
        );
    };
    if !(case.functions.is_empty() && case.overrides.is_empty()) {
        return refused(STATEMENT_REFUSAL.to_owned(), DUCKDB_CASE_EXTRAS.to_owned());
    }
    let mut probes: Vec<String> = Vec::new();
    for probe in &effect.state {
        match (probe.catalogue, &probe.table) {
            (None, Some(table)) => probes.push(table.clone()),
            _ => {
                return refused(
                    STATEMENT_REFUSAL.to_owned(),
                    "no rule reads catalogue facts on BigQuery; a probe reads a table's rows"
                        .to_owned(),
                );
            }
        }
    }
    match analyze_effect(
        (&case.setup, &effect.statements),
        &probes,
        DuckdbOptions::default(),
    ) {
        Ok(converted) => EffectConversion::Converted {
            setup: converted.setup,
            statements: converted.statements,
            probes: converted.probes,
            provenance: Box::new(converted.provenance),
        },
        Err(refusal) => refused(
            refused_construct(&refusal),
            format!("{}: {}", refusal.category, refusal.reason),
        ),
    }
}
