//! `effect_parts`: the SHA-256 of each part of an effect case its receipt names.

use sha2::{Digest, Sha256};

use crate::cases::models::{EffectParts, LoadedCase};

/// The hashes of `case`'s statements, setup, probes and session parameters, each over its canonical JSON; `None` for a case with no effect.
pub fn effect_parts(case: &LoadedCase) -> Option<EffectParts> {
    let effect = case.effect.as_ref()?;
    let hash = |json: serde_json::Result<Vec<u8>>| -> String {
        Sha256::digest(json.unwrap_or_default())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    };
    let setup: Vec<&String> = case.setup_sql.iter().chain(&case.setup).collect();
    Some(EffectParts {
        statements_sha256: hash(serde_json::to_vec(&effect.statements)),
        setup_sha256: hash(serde_json::to_vec(&setup)),
        state_sha256: hash(serde_json::to_vec(&effect.state)),
        parameters_sha256: hash(serde_json::to_vec(&case.session_parameters)),
    })
}
