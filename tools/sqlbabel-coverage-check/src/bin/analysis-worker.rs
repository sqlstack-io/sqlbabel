//! `analysis-worker`: `syntax-coverage` counting every allocation, for the depth probe's analysis workers.

use std::alloc::System;
use std::process::ExitCode;

use sqlbabel_coverage_check::cli::main::run_cli::run_cli;
use stats_alloc::{INSTRUMENTED_SYSTEM, StatsAlloc};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn main() -> ExitCode {
    run_cli()
}
