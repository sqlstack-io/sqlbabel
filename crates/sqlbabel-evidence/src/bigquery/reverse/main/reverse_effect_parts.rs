//! `reverse_effect_parts`: the hashes BigQuery's receipt of a DuckDB effect case's conversion names.

use crate::bigquery::reverse::_helpers::effect_judge::{converted_parts, replayable_effect};
use crate::cases::models::{EffectParts, LoadedCase};
use crate::verify::models::EffectConversion;
use crate::verify::types::CaseConverter;

/// The hashes of effect case `case`'s conversion that BigQuery's receipt of it names; `None` when the reverse arm does not replay the case or its conversion refuses, so no receipt exists.
pub fn reverse_effect_parts(
    case: &LoadedCase,
    converter: &dyn CaseConverter,
) -> Option<EffectParts> {
    if !replayable_effect(case) {
        return None;
    }
    let EffectConversion::Converted {
        setup,
        statements,
        probes,
        ..
    } = converter.convert_effect(case)
    else {
        return None;
    };
    Some(converted_parts(
        case,
        (setup.as_slice(), statements.as_slice(), probes.as_slice()),
    ))
}
