//! The converter seen from verification.

use std::collections::BTreeMap;

use sqlbabel_diagnostics::failures::models::FailureMode;

use crate::cases::models::LoadedCase;
use crate::constants::NO_EFFECT_RULE;
use crate::verify::models::{Conversion, EffectConversion};

/// Turns a case's source SQL into DuckDB SQL, or refuses.
pub trait CaseConverter: std::fmt::Debug + Sync {
    /// The conversion of `case`.
    fn convert(&self, case: &LoadedCase) -> Conversion;

    /// The source database's names of the result column types of `case` converted, if claimed; verify fails a recording naming others.
    fn source_types(&self, _case: &LoadedCase) -> Option<Vec<String>> {
        None
    }

    /// The result columns of `case` converted that hold bytes, which a target recording only text records in hex.
    fn binary_columns(&self, _case: &LoadedCase) -> Vec<String> {
        Vec::new()
    }

    /// The conversion of an effect case: its setup, statements and probes; a converter without effect rules refuses.
    fn convert_effect(&self, _case: &LoadedCase) -> EffectConversion {
        EffectConversion::Refused {
            reasons: vec![NO_EFFECT_RULE.to_owned()],
            constructs: vec!["statement".to_owned()],
        }
    }

    /// Each call of `case` whose arguments the converter types, by upper-case name and the arguments' type families, whether or not the case converts; none for a converter that does not type calls apart from converting.
    fn typed_calls(&self, _case: &LoadedCase) -> Vec<(String, Vec<String>)> {
        Vec::new()
    }

    /// The converted `sql` as users see it, or why laying it out changed more than whitespace.
    fn laid_out(&self, sql: &str) -> Result<String, String> {
        Ok(sql.to_owned())
    }
}

/// For each rule id, the failure modes it declares.
pub type FailureModes = BTreeMap<String, Vec<FailureMode>>;
