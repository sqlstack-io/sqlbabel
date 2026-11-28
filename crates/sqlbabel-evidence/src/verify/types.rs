//! The converter seen from verification.

use std::collections::BTreeMap;

use sqlbabel_diagnostics::failures::models::FailureMode;

use crate::cases::models::LoadedCase;
use crate::verify::models::Conversion;

/// Turns a case's source SQL into DuckDB SQL, or refuses.
pub trait CaseConverter: std::fmt::Debug + Sync {
    /// The conversion of `case`.
    fn convert(&self, case: &LoadedCase) -> Conversion;

    /// The source database's name for each result column's type of `case` converted, as its
    /// recording spells it, when the converter claims them; verify fails a case whose recording
    /// names other types.
    fn source_types(&self, _case: &LoadedCase) -> Option<Vec<String>> {
        None
    }

    /// The converted `sql` as users see it, or why laying it out changed more than whitespace.
    fn laid_out(&self, sql: &str) -> Result<String, String> {
        Ok(sql.to_owned())
    }
}

/// For each rule id, the failure modes it declares.
pub type FailureModes = BTreeMap<String, Vec<FailureMode>>;
