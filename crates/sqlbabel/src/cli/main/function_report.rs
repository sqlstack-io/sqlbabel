//! `function_report`: what `sqlbabel function` reports for a SQL function's body, for the command line and Python.

use std::path::Path;

use sqlbabel_convert::snowflake::analysis::main::convert_function::convert_function;
use sqlbabel_convert::snowflake::conversion::models::ConversionOptions;
use sqlbabel_convert::snowflake::session::main::parse_session::parse_session;
use sqlbabel_semantics::snowflake::typing::types::Schema;

use crate::analysis::main::override_macros::override_macros;
use crate::analysis::main::with_helpers::with_helpers;
use crate::analysis::main::with_overrides::with_overrides;
use crate::census::main::resolve_references::resolve_references;
use crate::cli::_helpers::project::project_choices;
use crate::cli::models::{ConvertedBody, PolicyArguments, RefusedBody};

/// `body` of the SQL function `name`, converted under `conversion` and `session` with `schema` declared besides the project's, and with the overrides and bind check `convert` would use; Err when the command cannot run (exit 2).
pub fn function_report(
    (conversion, schema, session): (&PolicyArguments, Option<&Schema>, &[String]),
    (overrides, verified_overrides, skip_bind_check): (Option<&Path>, &[String], bool),
    (name, body): (&str, &str),
) -> Result<Result<ConvertedBody, RefusedBody>, String> {
    let project = project_choices(conversion, (schema, session, overrides))?;
    let parameters = parse_session(&project.session)?;
    let spec = project.schema.functions.get(name).ok_or_else(|| {
        format!("no function {name} is declared; declare it in the project's functions folder")
    })?;
    let mut verified = project.verified_overrides;
    verified.extend_from_slice(verified_overrides);
    let overridden = with_overrides(
        ConversionOptions::default(),
        (project.overrides.as_deref(), &verified),
    )?;
    let chosen = |options: ConversionOptions| ConversionOptions {
        overrides: overridden.overrides.clone(),
        verified_overrides: overridden.verified_overrides.clone(),
        skip_bind_check,
        ..options
    };
    let body = resolve_references(body);
    Ok(
        match convert_function(
            (&body, spec),
            (&project.choices, &parameters),
            (&project.schema, chosen),
        ) {
            Ok(converted) => {
                let macros = with_helpers(
                    override_macros(&converted.provenance.divergences, &overridden),
                    &converted.body,
                );
                Ok(ConvertedBody { converted, macros })
            }
            Err(diagnostics) => Err(RefusedBody { body, diagnostics }),
        },
    )
}
