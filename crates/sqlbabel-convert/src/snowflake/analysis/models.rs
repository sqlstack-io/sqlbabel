//! Pipeline results.

use std::collections::{BTreeMap, BTreeSet};

use crate::snowflake::conversion::models::Converted;
use serde::Serialize;
use sqlbabel_diagnostics::classification::models::Occurrence;
use sqlbabel_diagnostics::refusals::models::Refusal;

/// What the pipeline found in one SQL input.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Analysis {
    /// Whether the input parsed.
    pub parsed: bool,
    /// Statements parsed.
    pub statements: usize,
    /// Every construct used, in source order.
    pub occurrences: Vec<Occurrence>,
    /// Every refusal; the input converts only when this is empty.
    pub refusals: Vec<Refusal>,
    /// The conversion of each statement that converted.
    pub conversions: Vec<Converted>,
}

/// What the caller allows, confirms and refuses on top of the built-in defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConversionChoices {
    /// The configuration file help names, such as `sqlbabel.toml`; none without one.
    pub config_file: Option<String>,
    /// The configuration's `[allow]` with the caller's allowances over it: known differences allowed (`true`) or refused (`false`).
    pub allow: BTreeMap<String, bool>,
    /// File choices that the caller did not override, for diagnostics with mixed sources.
    pub file_choices: BTreeSet<String>,
    /// Where help and reports say the allowances are set, such as `[testing.local] allow in project.toml`; the configuration file's `[allow]` when absent.
    pub allow_location: Option<String>,
    /// Refuse every known difference.
    pub strict: bool,
    /// A Python runtime registers the project's Python functions.
    pub python_runtime: bool,
    /// Function calls nested deeper than this are a parse error; the parser's default when absent.
    pub max_call_depth: Option<usize>,
}
