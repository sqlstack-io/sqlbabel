//! `convert_function`: a SQL project function's body converted as `sqlbabel function` converts it.

use std::collections::BTreeMap;

use crate::snowflake::catalogue::main::builtin_catalogue::builtin_catalogue;
use crate::snowflake::conversion::models::{ConversionOptions, ConvertedFunction};
use crate::snowflake::session::main::session_conversion_options::session_conversion_options;
use sqlbabel_diagnostics::diagnostics::constants::SESSION_PARAMETERS;
use sqlbabel_diagnostics::diagnostics::main::diagnose::diagnose;
use sqlbabel_diagnostics::diagnostics::main::unplaced_diagnostic::unplaced_diagnostic;
use sqlbabel_diagnostics::diagnostics::models::Diagnostic;
use sqlbabel_semantics::snowflake::typing::types::{FunctionSpec, Schema};

use crate::snowflake::analysis::main::analyze_function::analyze_function;
use crate::snowflake::analysis::main::with_divergence_help::with_divergence_help;
use crate::snowflake::analysis::models::ConversionChoices;

/// `body` as a DuckDB macro body under the caller's `choices` and the session's options as `chosen` adjusts them (overrides, bind check), or its diagnostics in order.
pub fn convert_function(
    (body, spec): (&str, &FunctionSpec),
    (choices, parameters): (&ConversionChoices, &BTreeMap<String, String>),
    (schema, chosen): (&Schema, impl FnOnce(ConversionOptions) -> ConversionOptions),
) -> Result<ConvertedFunction, Vec<Diagnostic>> {
    let options = match session_conversion_options(choices, parameters) {
        Ok((options, _)) => chosen(options),
        Err(reason) => {
            return Err(unplaced_diagnostic(SESSION_PARAMETERS, reason)
                .into_iter()
                .collect());
        }
    };
    analyze_function((body, spec), &builtin_catalogue(), (schema, &options)).map_err(|refusals| {
        with_divergence_help(&refusals, diagnose(&refusals, body), (choices, parameters))
    })
}
