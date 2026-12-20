//! A case recorded on PostgreSQL, converted by the PostgreSQL rules or refused.

use std::collections::BTreeMap;

use sqlbabel_convert::postgres::analysis::main::analyze::analyze;
use sqlbabel_convert::postgres::analysis::main::analyze_effect::analyze_effect;
use sqlbabel_convert::postgres::conversion::models::{Converted, EffectProbe};
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::verify::models::{Conversion, EffectConversion};

use crate::analysis::constants::{CASE_SETUP_UNREPLAYED, POSTGRES_CASE_EXTRAS, STATEMENT_REFUSAL};
use crate::analysis::main::refused_construct::refused_construct;

/// The PostgreSQL names of the result column types of the case converted, `None` when it refuses.
pub(crate) fn postgres_source_types(case: &LoadedCase) -> Option<Vec<String>> {
    match analyze(&case.source_sql) {
        Ok(converted) => Some(column_type_names(&converted)),
        Err(_) => None,
    }
}

/// The PostgreSQL names of a conversion's result column types.
fn column_type_names(converted: &Converted) -> Vec<String> {
    converted
        .columns
        .iter()
        .map(|(_, data_type)| data_type.name())
        .collect()
}

/// The case's one statement as DuckDB SQL, or why it refuses.
pub(crate) fn postgres_conversion(case: &LoadedCase) -> Conversion {
    let unsupported = match (
        case.setup.is_empty(),
        case.functions.is_empty() && case.overrides.is_empty(),
    ) {
        (false, _) => Some(CASE_SETUP_UNREPLAYED),
        (true, false) => Some(POSTGRES_CASE_EXTRAS),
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

/// An effect case's setup, statements and probes as DuckDB SQL, or why it refuses.
pub(crate) fn postgres_effect_conversion(case: &LoadedCase) -> EffectConversion {
    let Some(effect) = &case.effect else {
        return refused_effect(
            STATEMENT_REFUSAL.to_owned(),
            "the case runs no effect".to_owned(),
        );
    };
    if !(case.functions.is_empty() && case.overrides.is_empty()) {
        return refused_effect(
            STATEMENT_REFUSAL.to_owned(),
            POSTGRES_CASE_EXTRAS.to_owned(),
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
    match analyze_effect((&case.setup, &effect.statements), &probes) {
        Ok(converted) => EffectConversion::Converted {
            setup: converted.setup,
            statements: converted.statements,
            probes: converted.probes,
            provenance: Box::new(converted.provenance),
        },
        Err(refusal) => refused_effect(
            refused_construct(&refusal),
            format!("{}: {}", refusal.category, refusal.reason),
        ),
    }
}

/// An effect refusal of `construct` for `reason`.
fn refused_effect(construct: String, reason: String) -> EffectConversion {
    EffectConversion::Refused {
        reasons: vec![reason],
        constructs: vec![construct],
    }
}
