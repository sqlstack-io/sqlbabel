//! `sqlbabel function`: a SQL project function's body as a DuckDB macro, or why it is refused.

use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;

use serde::Serialize;
use sqlbabel_diagnostics::diagnostics::main::render_diagnostics::render_diagnostics;
use sqlbabel_diagnostics::diagnostics::models::Diagnostic;

use crate::cli::main::function_report::function_report;
use crate::cli::models::{ConvertedBody, FunctionArguments, RefusedBody};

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
    let converted = convert(arguments);
    match converted {
        Ok(converted) => {
            let _ = writeln!(
                stdout,
                "{}",
                serde_json::to_string_pretty(&converted).unwrap_or_default()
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

/// The converted body, or why it was refused or could not be converted.
fn convert(arguments: &FunctionArguments) -> Result<ConvertedBody, Failure> {
    let body = read_body(&arguments.body).map_err(Failure::Usage)?;
    function_report(
        (&arguments.conversion, None, &arguments.session),
        (None, &[], false),
        (&arguments.name, &body),
    )
    .map_err(Failure::Usage)?
    .map_err(|RefusedBody { body, diagnostics }| Failure::Refused { body, diagnostics })
}
