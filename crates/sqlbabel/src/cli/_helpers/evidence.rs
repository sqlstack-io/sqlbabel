//! Loading the evidence policy and cases for evidence commands, and the caller's conversion choices.

use crate::cli::constants::ALLOW_OPTION;
use sqlbabel_policy::config::constants::{ALLOW_ALL, ALLOW_DIFFERENCES_FLAG};
use std::collections::BTreeMap;
use std::path::Path;

use sqlbabel_convert::snowflake::analysis::models::ConversionChoices;
use sqlbabel_convert::snowflake::conversion::models::ConversionOptions;
use sqlbabel_convert::snowflake::session::main::configured_options::configured_options;
use sqlbabel_evidence::bigquery::profile::main::bigquery_evidence::bigquery_evidence;
use sqlbabel_evidence::cases::main::load_cases::load_cases;
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::clickhouse::profile::main::clickhouse_evidence::clickhouse_evidence;
use sqlbabel_evidence::databricks::profile::main::databricks_evidence::databricks_evidence;
use sqlbabel_evidence::reverse::types::ReverseTarget;
use sqlbabel_evidence::snowflake::profile::main::snowflake_evidence::snowflake_evidence;
use sqlbabel_parse::parsing::main::checked_call_depth::checked_call_depth;
use sqlbabel_policy::config::models::UserConfig;
use sqlbabel_policy::duckdb::main::duckdb_policy::duckdb_policy;
use sqlbabel_policy::policy::main::load_policy::load_policy;
use sqlbabel_policy::policy::models::{DuckdbTarget, Policy};

use crate::cli::models::{EvidencePaths, PolicyArguments};

pub(crate) struct Evidence {
    pub(crate) policy: Policy,
    pub(crate) cases: Vec<LoadedCase>,
}

/// Validate the shared DuckDB inputs with their inline BigQuery annotations, without adding those allowances to other targets.
pub(crate) fn load_evidence(paths: &EvidencePaths) -> Result<Evidence, String> {
    let policy = load_policy(&paths.evidence).map_err(|error| error.to_string())?;
    let cases = match policy.duckdb_target {
        DuckdbTarget::Bigquery => load_cases(&paths.cases, &policy),
        DuckdbTarget::ClickHouse | DuckdbTarget::Databricks | DuckdbTarget::Snowflake => {
            let mut source = policy.clone();
            source
                .divergences
                .extend(duckdb_policy().divergences.clone());
            load_cases(&paths.cases, &source).map(|mut cases| {
                for case in &mut cases {
                    if let Some(id) = &case.expected_divergence
                        && !policy.divergences.contains_key(id)
                    {
                        case.expected_divergence = None;
                    }
                }
                cases
            })
        }
    }
    .map_err(|error| error.to_string())?;
    Ok(Evidence { policy, cases })
}

pub(crate) fn reverse_target(target: DuckdbTarget) -> &'static dyn ReverseTarget {
    match target {
        DuckdbTarget::Bigquery => bigquery_evidence(),
        DuckdbTarget::ClickHouse => clickhouse_evidence(),
        DuckdbTarget::Databricks => databricks_evidence(),
        DuckdbTarget::Snowflake => snowflake_evidence(),
    }
}

/// The known differences the caller's choices allow, with the user's `[allow]` applied.
pub(crate) fn divergence_options(choices: &ConversionChoices) -> ConversionOptions {
    configured_options(choices)
}

/// Parses `--max-call-depth`, a whole number from 1 up to the parser's fixed nesting ceiling.
pub(crate) fn parse_call_depth(depth: &str) -> Result<usize, String> {
    let depth: usize = depth
        .trim()
        .parse()
        .map_err(|_| format!("--max-call-depth needs a whole number, not `{depth}`"))?;
    checked_call_depth(depth)
}

/// Parses `10%` and similar into a percentage between 0 and 100.
pub(crate) fn parse_percent(sample: &str) -> Result<f64, String> {
    let invalid = || format!("--sample needs a percentage such as 10%, not `{sample}`");
    let number = sample.trim().strip_suffix('%').ok_or_else(invalid)?;
    match number.trim().parse::<f64>() {
        Ok(percent) if (0.0..=100.0).contains(&percent) => Ok(percent),
        Ok(_) | Err(_) => Err(invalid()),
    }
}

/// The caller's flags and configuration as conversion reads them, naming the file as the caller gave it.
pub(crate) fn conversion_choices(
    arguments: &PolicyArguments,
    (config, config_file): (&UserConfig, Option<&Path>),
) -> ConversionChoices {
    let (allow, location) = allowances(arguments, config.allow.clone());
    ConversionChoices {
        config_file: config_file.map(|path| path.display().to_string()),
        file_choices: config
            .allow
            .keys()
            .filter(|name| !arguments.allow_differences && !arguments.allow.contains_key(*name))
            .cloned()
            .collect(),
        allow,
        allow_location: location,
        strict: arguments.strict,
        python_runtime: arguments.python_runtime || config.project.python_runtime,
        max_call_depth: arguments.parse.max_call_depth,
    }
}

/// A command-line wildcard replaces the file. API choices override only the names supplied.
pub(crate) fn allowances(
    arguments: &PolicyArguments,
    mut allow: BTreeMap<String, bool>,
) -> (BTreeMap<String, bool>, Option<String>) {
    if arguments.defer_allowances {
        allow.extend(arguments.allow.clone());
        allow.retain(|_, enabled| !*enabled);
        return (allow, None);
    }
    if arguments.allow_differences {
        return (
            BTreeMap::from([(ALLOW_ALL.to_owned(), true)]),
            Some(ALLOW_DIFFERENCES_FLAG.to_owned()),
        );
    }
    allow.extend(arguments.allow.clone());
    let location = arguments
        .allow_location
        .clone()
        .or_else(|| (!arguments.allow.is_empty()).then(|| ALLOW_OPTION.to_owned()));
    (allow, location)
}
