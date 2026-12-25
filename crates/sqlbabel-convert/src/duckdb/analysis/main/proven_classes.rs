//! The type classes of a typed step a writer lists as proven, which `step-proofs` checks against the evidence.

/// The proof directories of typed step `id`'s classes that `writer` lists as proven; it marks a site of any other class unverified.
pub fn proven_classes(writer: &str, id: &str) -> Vec<String> {
    match writer {
        #[cfg(feature = "databricks")]
        "databricks" => crate::duckdb::conversion::_helpers::databricks::step_numbers::PROVEN_CLASSES
            .iter()
            .filter(|(step, _)| *step == id)
            .map(|(_, dir)| (*dir).to_owned())
            .collect(),
        _ => {
            let _ = id;
            Vec::new()
        }
    }
}
