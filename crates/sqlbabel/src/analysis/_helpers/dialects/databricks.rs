//! A case recorded on Databricks SQL, converted by the Databricks rules or refused.

use std::collections::BTreeMap;

use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_convert::databricks::analysis::main::analyze::analyze;
use sqlbabel_convert::databricks::analysis::main::analyze_effect::analyze_effect;
use sqlbabel_convert::databricks::conversion::models::EffectProbe;
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::verify::models::{Conversion, EffectConversion};

use crate::analysis::constants::{
    CASE_SETUP_UNREPLAYED, DATABRICKS_CASE_EXTRAS, STATEMENT_REFUSAL,
};
use crate::analysis::main::refused_construct::refused_construct;
use crate::analysis::main::with_helpers::with_helpers;

/// The Databricks names of the result column types of the case converted, `None` when it refuses.
pub(crate) fn databricks_source_types(case: &LoadedCase) -> Option<Vec<String>> {
    match analyze(&case.source_sql) {
        Ok(converted) => Some(
            converted
                .columns
                .iter()
                .map(|(_, data_type)| data_type.name())
                .collect(),
        ),
        Err(_) => None,
    }
}

/// The case's one statement as DuckDB SQL, or why it refuses.
pub(crate) fn databricks_conversion(case: &LoadedCase) -> Conversion {
    let unsupported = match (
        case.setup.is_empty(),
        case.functions.is_empty() && case.overrides.is_empty(),
    ) {
        (false, _) => Some(CASE_SETUP_UNREPLAYED),
        (true, false) => Some(DATABRICKS_CASE_EXTRAS),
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

/// An effect case's setup, statements and probes as DuckDB SQL, or why it refuses.
pub(crate) fn databricks_effect_conversion(case: &LoadedCase) -> EffectConversion {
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
        return refused(
            STATEMENT_REFUSAL.to_owned(),
            DATABRICKS_CASE_EXTRAS.to_owned(),
        );
    }
    let mut probes: Vec<EffectProbe> = Vec::new();
    for probe in &effect.state {
        probes.push(EffectProbe {
            catalogue: probe.catalogue.map(|kind| kind.name().to_owned()),
            table: probe.table.clone(),
            names: probe.names.clone(),
        });
    }
    match analyze_effect((&case.setup, &effect.statements), &probes, effect.returning) {
        Ok(converted) => EffectConversion::Converted {
            setup: {
                let texts: Vec<&str> = converted
                    .setup
                    .iter()
                    .chain(&converted.statements)
                    .chain(&converted.probes)
                    .map(String::as_str)
                    .collect();
                helper_statements(&texts)
                    .into_iter()
                    .chain(converted.setup)
                    .collect()
            },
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
