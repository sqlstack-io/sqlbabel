//! A case recorded on BigQuery, converted by the BigQuery rules or refused.

use std::collections::BTreeMap;

use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_convert::bigquery::analysis::main::analyze::analyze;
use sqlbabel_convert::bigquery::analysis::main::analyze_effect::analyze_effect;
use sqlbabel_convert::bigquery::conversion::models::EffectProbe;
use sqlbabel_evidence::cases::models::{LoadedCase, StateProbe};
use sqlbabel_evidence::verify::models::{Conversion, EffectConversion};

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

/// The case's setup, statements and probes as DuckDB SQL, or why they refuse. BigQuery returns no rows for a statement under test, so a `returning` case is refused.
pub(crate) fn bigquery_effect_conversion(case: &LoadedCase) -> EffectConversion {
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
    if !(case.functions.is_empty() && case.overrides.is_empty()) || effect.returning {
        return refused(
            STATEMENT_REFUSAL.to_owned(),
            BIGQUERY_CASE_EXTRAS.to_owned(),
        );
    }
    let probes: Vec<EffectProbe> = effect.state.iter().map(effect_probe).collect();
    match analyze_effect((&case.setup, &effect.statements), &probes) {
        Ok(converted) => {
            let texts: Vec<&str> = converted
                .setup
                .iter()
                .chain(&converted.statements)
                .chain(&converted.probes)
                .map(String::as_str)
                .collect();
            EffectConversion::Converted {
                setup: helper_statements(&texts)
                    .into_iter()
                    .chain(converted.setup)
                    .collect(),
                statements: converted.statements,
                probes: converted.probes,
                provenance: Box::new(converted.provenance),
            }
        }
        Err(refusal) => refused(
            refused_construct(&refusal),
            format!("{}: {}", refusal.category, refusal.reason),
        ),
    }
}

/// A case's state probe as the BigQuery converter reads it.
fn effect_probe(probe: &StateProbe) -> EffectProbe {
    EffectProbe {
        catalogue: probe.catalogue.map(|kind| kind.name().to_owned()),
        table: probe.table.clone(),
        names: probe.names.clone(),
    }
}
