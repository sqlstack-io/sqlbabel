//! `python_functions`: the Python functions converted SQL calls.

use std::collections::{BTreeMap, BTreeSet};

use sqlbabel_convert::snowflake::conversion::constants::{
    DIGEST_SIGNATURE, SHA2_HANDLER, XML_SIGNATURES,
};
use sqlbabel_policy::policy::constants::PROJECT_UDF;
use sqlbabel_semantics::snowflake::typing::types::Schema;

use crate::analysis::_helpers::functions::case_functions::python_signature;
use crate::analysis::models::PythonSignature;

/// The Python functions whose `project_udf:<NAME>` labels `divergences` holds, by name.
pub fn python_functions(
    divergences: &BTreeMap<String, BTreeSet<String>>,
    schema: &Schema,
) -> Result<Vec<PythonSignature>, String> {
    let prefix = format!("{PROJECT_UDF}:");
    let mut signatures: Vec<PythonSignature> = Vec::new();
    for name in divergences
        .keys()
        .filter_map(|label| label.strip_prefix(&prefix))
    {
        if let Some(spec) = schema.functions.get(name)
            && matches!(
                spec.returns,
                sqlbabel_semantics::snowflake::typing::types::FunctionReturns::Scalar(_)
            )
        {
            signatures.push(python_signature(name, spec)?);
        } else if let Some((_, arguments)) = XML_SIGNATURES
            .iter()
            .chain([&DIGEST_SIGNATURE])
            .find(|(key, _)| *key == name)
        {
            signatures.push(PythonSignature {
                name: name.to_owned(),
                abi: if name == SHA2_HANDLER {
                    "digest-v1"
                } else {
                    "xml-v1"
                }
                .to_owned(),
                arguments: arguments.iter().map(|s| (*s).to_owned()).collect(),
                returns: "VARCHAR".to_owned(),
                volatility: "immutable".to_owned(),
                null_input: "returns_null".to_owned(),
            });
        }
    }
    Ok(signatures)
}
