//! `function_report`: what `sqlbabel function` reports for a SQL function's body, for the command line and Python.

use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_convert::snowflake::analysis::main::convert_function::convert_function;
use sqlbabel_convert::snowflake::session::main::parse_session::parse_session;
use sqlbabel_semantics::snowflake::typing::types::Schema;

use crate::census::main::resolve_references::resolve_references;
use crate::cli::_helpers::project::project_choices;
use crate::cli::models::{ConvertedBody, PolicyArguments, RefusedBody};

/// `body` of the SQL function `name`, converted under `conversion` and `session` with `schema` declared besides the project's; Err when the command cannot run (exit 2).
pub fn function_report(
    (conversion, schema, session): (&PolicyArguments, Option<&Schema>, &[String]),
    (name, body): (&str, &str),
) -> Result<Result<ConvertedBody, RefusedBody>, String> {
    let project = project_choices(conversion, (schema, session, None))?;
    let parameters = parse_session(&project.session)?;
    let spec = project.schema.functions.get(name).ok_or_else(|| {
        format!("no function {name} is declared; declare it in the project's functions folder")
    })?;
    let body = resolve_references(body);
    Ok(
        match convert_function(
            (&body, spec),
            (&project.choices, &parameters),
            &project.schema,
        ) {
            Ok(converted) => {
                let macros = helper_statements(&[&converted.body]);
                Ok(ConvertedBody { converted, macros })
            }
            Err(diagnostics) => Err(RefusedBody { body, diagnostics }),
        },
    )
}
