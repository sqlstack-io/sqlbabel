//! Refuse compound assignments before a reader can treat them as replacement values.

use serde_json::Value;
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::models::Refusal;

/// Only plain `=` assignments have no third field.
pub(crate) fn plain_assignments(items: &[Value]) -> Result<(), Refusal> {
    if let Some(operator) = items.iter().find_map(|item| item.get(2)) {
        return Err(missing(
            Construct::new(ConstructFamily::Node, "update"),
            format!("compound UPDATE assignment {operator} cannot be converted"),
        ));
    }
    Ok(())
}
