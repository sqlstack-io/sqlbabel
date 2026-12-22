//! The project folder: its configuration, schema, session and overrides, under the caller's flags; and, for a source dialect other than Snowflake, the known differences a caller allows, refuses and confirms. Every dialect reads one `[allow]`, which may name any dialect's known differences.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use sqlbabel_convert::snowflake::analysis::models::ConversionChoices;
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::main::refused_divergence::refused_divergence;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::bigquery::main::bigquery_policy::bigquery_policy;
use sqlbabel_policy::config::constants::CONFIG_FILE_NAME;
use sqlbabel_policy::config::main::check_allow::check_allow;
use sqlbabel_policy::config::main::load_config::load_config;
use sqlbabel_policy::config::models::UserConfig;
use sqlbabel_policy::databricks::main::databricks_policy::databricks_policy;
use sqlbabel_policy::duckdb::main::duckdb_clickhouse_policy::duckdb_clickhouse_policy;
use sqlbabel_policy::duckdb::main::duckdb_databricks_policy::duckdb_databricks_policy;
use sqlbabel_policy::duckdb::main::duckdb_policy::duckdb_policy;
use sqlbabel_policy::duckdb::main::duckdb_snowflake_policy::duckdb_snowflake_policy;
use sqlbabel_policy::policy::main::evidence_policy::evidence_policy;
use sqlbabel_policy::policy::models::{BuiltinDefault, Policy};
use sqlbabel_policy::postgres::main::postgres_policy::postgres_policy;
use sqlbabel_policy::sqlite::main::sqlite_policy::sqlite_policy;
use sqlbabel_semantics::snowflake::typing::types::Schema;

use crate::cli::_helpers::evidence::{allowances, conversion_choices};
use crate::cli::constants::{ALLOW_OPTION, CONSTRUCT_FAMILIES, PYTHON_RUNTIME_OPTION};
use crate::cli::models::{DeclaredSetting, DialectChoices, PolicyArguments, ProjectChoices};
use crate::project::constants::OVERRIDES_FOLDER;
use crate::project::main::project_folder::project_folder;
use crate::project::main::project_schema::project_schema;
use sqlbabel_policy::config::constants::ALLOW_ALL;
use sqlbabel_policy::config::main::expand_allow::expand_allow;

/// The project choices of `conversion.project` and its configuration, under the caller's flags.
pub(crate) fn project_choices(
    conversion: &PolicyArguments,
    (schema, session, overrides): (Option<&Schema>, &[String], Option<&Path>),
) -> Result<ProjectChoices, String> {
    let root = conversion
        .project
        .clone()
        .unwrap_or_else(|| PathBuf::from("."));
    if !root.is_dir() {
        return Err(format!(
            "the project folder {} does not exist",
            root.display()
        ));
    }
    let project_file = root.join(CONFIG_FILE_NAME);
    let config_file = match (conversion.no_config, conversion.config.clone()) {
        (true, _) => None,
        (false, Some(path)) if !path.is_file() => {
            return Err(format!(
                "no configuration file at {}; pass --config with an existing file, or leave it \
                 out to use the project's sqlbabel.toml or, without one, the defaults",
                path.display()
            ));
        }
        (false, Some(path)) => Some(path),
        (false, None) => Some(project_file).filter(|path| path.is_file()),
    };
    let config = match &config_file {
        Some(path) => load_config(path, &every_policy()).map_err(|error| error.to_string())?,
        None => UserConfig::default(),
    };
    let place: &str = conversion.allow_location.as_deref().unwrap_or(ALLOW_OPTION);
    check_allow(
        &conversion.allow,
        &every_policy(),
        (place, PYTHON_RUNTIME_OPTION),
    )?;
    let mut conversion = conversion.clone();
    conversion.python_runtime |= config.project.python_runtime;
    let given: BTreeSet<String> = session
        .iter()
        .filter_map(|setting| setting.split_once('='))
        .map(|(name, _)| name.trim().to_ascii_uppercase())
        .collect();
    let session: Vec<String> = config
        .project
        .session
        .iter()
        .filter(|(name, _)| !given.contains(&name.to_ascii_uppercase()))
        .map(|(name, value)| format!("{name}={}", value.text()))
        .chain(session.iter().cloned())
        .collect();
    let overrides = match overrides {
        Some(path) => Some(path.to_path_buf()),
        None => project_folder(&root, config.replace.folder.as_deref(), OVERRIDES_FOLDER)?,
    };
    let (schema, warnings) = project_schema(&root, &config.project, schema)?;
    let shown = config_file.as_ref().map(|_| match &conversion.config {
        Some(path) => path.clone(),
        None => PathBuf::from(format!("the project's {CONFIG_FILE_NAME}")),
    });
    let choices: ConversionChoices = conversion_choices(&conversion, (&config, shown.as_deref()));
    let verified_overrides: Vec<String> = config
        .replace
        .verified
        .iter()
        .map(|(name, hash)| format!("{name}={hash}"))
        .collect();
    Ok(ProjectChoices {
        bindings: config.bind,
        schema,
        warnings,
        session,
        overrides,
        verified_overrides,
        conversion,
        choices,
    })
}

/// The policy of every dialect, whose known differences one `[allow]` may name.
pub(crate) fn every_policy() -> [&'static Policy; 9] {
    [
        evidence_policy(),
        databricks_policy(),
        postgres_policy(),
        sqlite_policy(),
        bigquery_policy(),
        duckdb_policy(),
        duckdb_clickhouse_policy(),
        duckdb_databricks_policy(),
        duckdb_snowflake_policy(),
    ]
}

/// The known differences `conversion` and its configuration refuse, and the assumptions `session` confirms, for `dialect` under `policy`, which declares the session parameters `declared`. The configuration is `--config`'s file or `./sqlbabel.toml`; `dialect` applies the allowances `policy` knows and the file's session settings it declares, and ignores the rest.
pub(crate) fn dialect_choices(
    conversion: &PolicyArguments,
    session: &[String],
    (dialect, policy, declared): (&str, &Policy, &[DeclaredSetting]),
) -> Result<DialectChoices, String> {
    let config_file = match (conversion.no_config, conversion.config.clone()) {
        (true, _) => None,
        (false, Some(path)) if !path.is_file() => {
            return Err(format!(
                "no configuration file at {}; pass --config with an existing file, or leave it \
                 out to use ./{CONFIG_FILE_NAME} or, without one, the defaults",
                path.display()
            ));
        }
        (false, Some(path)) => Some(path),
        (false, None) => Some(
            conversion
                .project
                .as_deref()
                .unwrap_or(Path::new("."))
                .join(CONFIG_FILE_NAME),
        )
        .filter(|path| path.is_file()),
    };
    let config = match &config_file {
        Some(path) => load_config(path, &every_policy()).map_err(|error| error.to_string())?,
        None => UserConfig::default(),
    };
    let place: &str = conversion.allow_location.as_deref().unwrap_or(ALLOW_OPTION);
    check_allow(
        &conversion.allow,
        &every_policy(),
        (place, PYTHON_RUNTIME_OPTION),
    )?;
    let shown = config_file.as_ref().map(|_| match &conversion.config {
        Some(path) => path.display().to_string(),
        None => format!("the project's {CONFIG_FILE_NAME}"),
    });
    let (allow, location) = allowances(conversion, config.allow);
    let allow = expand_allow(allow, policy);
    let mut allowed: BTreeMap<String, String> = BTreeMap::new();
    for (name, allowance) in &allow {
        let place = if conversion.allow_differences
            || conversion.allow.contains_key(name)
            || conversion.allow.get(ALLOW_ALL) == Some(&true)
        {
            location.clone()
        } else {
            shown.clone()
        };
        if *allowance && let Some(place) = place {
            allowed.insert(name.clone(), place);
        }
    }
    let named: BTreeSet<String> = session
        .iter()
        .filter_map(|setting| setting.split_once('='))
        .map(|(name, _)| name.trim().to_ascii_uppercase())
        .collect();
    let place: &str = shown.as_deref().unwrap_or(CONFIG_FILE_NAME);
    let mut confirmed: BTreeSet<String> = BTreeSet::new();
    for (name, value) in &config.project.session {
        let name = name.to_ascii_uppercase();
        let Some(known) = declared.iter().find(|known| known.name == name) else {
            continue;
        };
        if named.contains(&name) {
            continue;
        }
        let value = value.text();
        if !(known.valid)(&value) {
            return Err(format!(
                "{place} sets [project.session] {name} = {value}: {}, or pass --no-config, or \
                 --config with another file",
                known.rejected
            ));
        }
        allowed.insert(
            known.confirms.to_owned(),
            format!("[project.session] {name} in {place}"),
        );
        confirmed.insert(known.confirms.to_owned());
    }
    for setting in session {
        let (name, assumption) = confirmed_by(setting, dialect, declared)?;
        allowed.insert(assumption.to_owned(), format!("--session {name}"));
        confirmed.insert(assumption.to_owned());
    }
    let refused: BTreeSet<String> = policy
        .divergences
        .iter()
        .filter(
            |(name, divergence)| match (conversion.strict, allow.get(*name)) {
                (_, Some(false)) => true,
                (true, _) => !confirmed.contains(*name) && !divergence.kept_under_strict,
                (false, Some(true)) => false,
                (false, None) => divergence.default == BuiltinDefault::Refuse,
            },
        )
        .map(|(name, _)| name.clone())
        .collect();
    Ok(DialectChoices {
        project: config.project,
        refused,
        confirmed,
        allowed,
    })
}

/// Read only table declarations, without loading Snowflake functions or overrides.
pub(crate) fn duckdb_sources(
    conversion: &PolicyArguments,
    choices: &DialectChoices,
) -> Result<(serde_json::Map<String, serde_json::Value>, Vec<String>), String> {
    use crate::project::main::duckdb_tables::duckdb_tables;

    if conversion.no_config && conversion.project.is_none() {
        return Ok(Default::default());
    }
    let root = conversion
        .project
        .as_deref()
        .or_else(|| {
            conversion
                .config
                .as_deref()
                .and_then(Path::parent)
                .filter(|path| !path.as_os_str().is_empty())
        })
        .unwrap_or(Path::new("."));
    if !root.is_dir() {
        return Err(format!(
            "the project folder {} does not exist",
            root.display()
        ));
    }
    duckdb_tables(root, &choices.project)
}

/// The refusal of each construct whose conversion relies on a known difference `choices` refuses.
pub(crate) fn refused_uses(
    choices: &DialectChoices,
    used: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<Refusal> {
    let mut refusals: Vec<Refusal> = Vec::new();
    for (name, keys) in used {
        if choices.refused.contains(name) {
            refusals.extend(
                keys.iter()
                    .map(|key| refused_divergence(construct(key), name)),
            );
        }
    }
    refusals
}

/// A warning for each assumption in `used` that no session setting of `declared` confirms, naming the setting that would.
pub(crate) fn unconfirmed_assumptions(
    choices: &DialectChoices,
    used: &BTreeMap<String, BTreeSet<String>>,
    (policy, declared): (&Policy, &[DeclaredSetting]),
) -> Vec<String> {
    let mut warnings: Vec<String> = Vec::new();
    for name in used.keys() {
        let assumed = policy
            .divergences
            .get(name)
            .is_some_and(|divergence| divergence.assumption);
        if !assumed || choices.confirmed.contains(name) {
            continue;
        }
        let setting = declared.iter().find(|setting| setting.confirms == name);
        let confirm = setting
            .map(|setting| format!("; confirm it with --session {}=<value>", setting.name))
            .unwrap_or_default();
        warnings.push(format!(
            "the converted SQL assumes `{name}`, which gives a wrong value where it does not \
             hold{confirm}; `sqlbabel explain {name}` says when it holds"
        ));
    }
    warnings
}

/// The declared name of `setting`, `NAME=VALUE`, and the assumption it confirms, or why `dialect` refuses it.
fn confirmed_by<'a>(
    setting: &str,
    dialect: &str,
    declared: &'a [DeclaredSetting],
) -> Result<(&'a str, &'a str), String> {
    let (name, value) = setting
        .split_once('=')
        .map(|(name, value)| (name.trim().to_ascii_uppercase(), value.trim()))
        .ok_or_else(|| format!("--session {setting} is no NAME=VALUE"))?;
    let names: Vec<&str> = declared.iter().map(|known| known.name).collect();
    let Some(known) = declared.iter().find(|known| known.name == name) else {
        let takes = match names.is_empty() {
            true => "it takes none".to_owned(),
            false => format!("it takes only {}", names.join(", ")),
        };
        return Err(format!(
            "--dialect {dialect} takes no session parameter `{name}`; {takes}"
        ));
    };
    match (known.valid)(value) {
        true => Ok((known.name, known.confirms)),
        false => Err(format!("--session {name}={value}: {}", known.rejected)),
    }
}

/// The construct a provenance key such as `fn:SIN` names.
fn construct(key: &str) -> Construct {
    let (prefix, name) = key.split_once(':').unwrap_or(("fn", key));
    let family = CONSTRUCT_FAMILIES
        .into_iter()
        .find(|family| family.prefix() == prefix)
        .unwrap_or(ConstructFamily::Function);
    Construct::new(family, name)
}
