//! A case recorded on SQLite, converted by the SQLite rules or refused.

use std::collections::BTreeMap;

use sqlbabel_blocks::layout::main::checked_layout::checked_layout;
use sqlbabel_convert::sqlite::analysis::main::analyze_bound::analyze_bound;
use sqlbabel_convert::sqlite::analysis::main::analyze_effect::analyze_effect;
use sqlbabel_convert::sqlite::conversion::models::{Converted, EffectProbe};
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::verify::models::{Conversion, EffectConversion};
use sqlbabel_format::FormatDialect;

use crate::analysis::constants::{
    BOUND_EXECUTE, BOUND_STATEMENT, CASE_SETUP_UNREPLAYED, SQLITE_CASE_EXTRAS, STATEMENT_REFUSAL,
};
use crate::analysis::main::refused_construct::refused_construct;

/// The SQLite storage class names of the result columns of the case converted, `None` when it refuses.
pub(crate) fn sqlite_source_types(case: &LoadedCase) -> Option<Vec<String>> {
    match analyze_bound(&case.source_sql, &bindings(case)) {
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

/// The case's bindings as the converter reads them: each marker with its literal.
fn bindings(case: &LoadedCase) -> Vec<(String, String)> {
    case.bindings
        .iter()
        .map(|binding| (binding.marker.clone(), binding.value.clone()))
        .collect()
}

/// The case's one statement as DuckDB SQL, or why it refuses; a statement naming parameters is prepared as `bound` and executed with the case's values, as a caller binding them would run it.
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
    match analyze_bound(&case.source_sql, &bindings(case)) {
        Ok(converted) if !converted.parameters.is_empty() => {
            if let Err(reason) = checked_layout(&converted.sql, FormatDialect::DuckDB) {
                return Conversion::Refused {
                    reasons: vec![format!(
                        "the statement a bound case prepares fails the layout check: {reason}"
                    )],
                    constructs: vec![STATEMENT_REFUSAL.to_owned()],
                };
            }
            Conversion::Converted {
                sql: format!("{BOUND_EXECUTE}{})", converted.parameters.join(", ")),
                setup: vec![format!("PREPARE {BOUND_STATEMENT} AS {}", converted.sql)],
                provenance: Box::new(converted.provenance),
                raises: BTreeMap::new(),
                python: None,
            }
        }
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
pub(crate) fn sqlite_effect_conversion(case: &LoadedCase) -> EffectConversion {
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
        return refused(STATEMENT_REFUSAL.to_owned(), SQLITE_CASE_EXTRAS.to_owned());
    }
    let mut probes: Vec<EffectProbe> = Vec::new();
    for probe in &effect.state {
        probes.push(EffectProbe {
            catalogue: probe.catalogue.map(|kind| kind.name().to_owned()),
            table: probe.table.clone(),
            names: probe.names.clone(),
        });
    }
    match analyze_effect((&case.setup, &effect.statements), &probes, &[]) {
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
