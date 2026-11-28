//! `sqlbabel`: the command line.

use std::process::ExitCode;

use sqlbabel::cli::main::run_cli::run_cli;

fn main() -> ExitCode {
    run_cli()
}
