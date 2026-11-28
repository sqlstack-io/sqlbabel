//! `sqlbabel function`: a SQL project function's body as a DuckDB macro, or why it is refused.

use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;

use serde::Serialize;
use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_convert::snowflake::conversion::models::ConvertedFunction;
use sqlbabel_diagnostics::diagnostics::main::render_diagnostics::render_diagnostics;
use sqlbabel_diagnostics::diagnostics::models::Diagnostic;

use crate::census::main::resolve_references::resolve_references;
use crate::cli::_helpers::project::project_choices;
use crate::cli::models::{FunctionArguments, FunctionInputs};
use sqlbabel_convert::snowflake::analysis::main::convert_function::convert_function;
use sqlbabel_convert::snowflake::session::main::parse_session::parse_session;

/// The path naming standard input.
const STDIN_PATH: &str = "-";
/// How diagnostics name standard input.
const STDIN_NAME: &str = "<stdin>";

/// Why a function did not convert.
enum Failure {
    /// The command could not run: an argument or file is unusable.
    Usage(String),
    /// The body was read and refused, for these reasons.
    Refused {
        body: String,
        diagnostics: Vec<Diagnostic>,
    },
}

/// What a converted `function` prints: the function and the helper macros its body calls.
#[derive(Serialize)]
struct FunctionOutput<'converted> {
    #[serde(flatten)]
    converted: &'converted ConvertedFunction,
    macros: Vec<String>,
}

/// What `function` prints on standard output when the body is refused.
#[derive(Serialize)]
struct FunctionRefusal<'report> {
    converted: bool,
    name: &'report str,
    refusals: &'report [Diagnostic],
}

pub(crate) fn function_command(
    arguments: &FunctionArguments,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> ExitCode {
    let _ = writeln!(stderr, "sqlbabel function: converting {}…", arguments.name);
    let converted = function_inputs(arguments)
        .map_err(Failure::Usage)
        .and_then(|inputs| convert(arguments, &inputs));
    match converted {
        Ok(converted) => {
            let _ = writeln!(
                stdout,
                "{}",
                serde_json::to_string_pretty(&FunctionOutput {
                    converted: &converted,
                    macros: helper_statements(&[&converted.body]),
                })
                .unwrap_or_default()
            );
            let _ = writeln!(
                stderr,
                "sqlbabel function: done, {} converts",
                arguments.name
            );
            ExitCode::SUCCESS
        }
        Err(Failure::Usage(error)) => {
            let _ = writeln!(stderr, "sqlbabel function: failed: {error}");
            ExitCode::from(2)
        }
        Err(Failure::Refused { body, diagnostics }) => {
            let report = FunctionRefusal {
                converted: false,
                name: &arguments.name,
                refusals: &diagnostics,
            };
            let _ = writeln!(
                stdout,
                "{}",
                serde_json::to_string_pretty(&report).unwrap_or_default()
            );
            let _ = write!(
                stderr,
                "{}",
                render_diagnostics(&diagnostics, &body, &shown_path(&arguments.body))
            );
            let _ = writeln!(stderr, "sqlbabel function: refused {}", arguments.name);
            ExitCode::FAILURE
        }
    }
}

/// The session parameters, schema and choices of the project and flags; an error is a usage error.
fn function_inputs(arguments: &FunctionArguments) -> Result<FunctionInputs, String> {
    let project = project_choices(&arguments.conversion, (None, &arguments.session, None))?;
    Ok(FunctionInputs {
        choices: project.choices,
        parameters: parse_session(&project.session)?,
        schema: project.schema,
    })
}

/// How diagnostics name the body's file.
fn shown_path(path: &Path) -> String {
    match path.as_os_str() == STDIN_PATH {
        true => STDIN_NAME.to_owned(),
        false => path.display().to_string(),
    }
}

/// The body, from its file or from standard input when the path is `-`.
fn read_body(path: &Path) -> Result<String, String> {
    match path.as_os_str() == STDIN_PATH {
        true => {
            let mut body = String::new();
            std::io::stdin()
                .read_to_string(&mut body)
                .map_err(|error| format!("cannot read standard input: {error}"))?;
            Ok(body)
        }
        false => std::fs::read_to_string(path)
            .map_err(|error| format!("cannot read {}: {error}", path.display())),
    }
}

fn convert(
    arguments: &FunctionArguments,
    FunctionInputs {
        choices,
        parameters,
        schema,
    }: &FunctionInputs,
) -> Result<ConvertedFunction, Failure> {
    let spec = schema.functions.get(&arguments.name).ok_or_else(|| {
        Failure::Usage(format!(
            "no function {} is declared; declare it in the project's functions folder",
            arguments.name
        ))
    })?;
    let body = resolve_references(&read_body(&arguments.body).map_err(Failure::Usage)?);
    convert_function((&body, spec), (choices, parameters), schema)
        .map_err(|diagnostics| Failure::Refused { diagnostics, body })
}
