//! Type aliases of step proofs.

use crate::steps::models::StepClass;

/// A writer's type classes of a typed step, or `None` for a step of fixed types; empty when the writer lowers no tuple of it.
pub type CurrentClasses = fn(&str, &str) -> Result<Option<Vec<StepClass>>, String>;
