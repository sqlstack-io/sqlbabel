//! `configured_choices`: a user's `sqlbabel.toml` text as conversion reads it, without a file.

use std::collections::BTreeMap;

use crate::snowflake::analysis::models::ConversionChoices;
use crate::snowflake::session::main::parse_session::parse_session;
use sqlbabel_policy::config::constants::CONFIG_FILE_NAME;
use sqlbabel_policy::config::main::parse_config::parse_config;
use sqlbabel_policy::policy::main::evidence_policy::evidence_policy;

/// The choices of config `text` under `strict`, and its session with `parameters` overriding it.
pub fn configured_choices(
    text: &str,
    strict: bool,
    parameters: &BTreeMap<String, String>,
) -> Result<(ConversionChoices, BTreeMap<String, String>), String> {
    let config = parse_config(text, &[evidence_policy()])?;
    let settings: Vec<String> = config
        .project
        .session
        .iter()
        .map(|(name, value)| format!("{name}={}", value.text()))
        .collect();
    let mut session = parse_session(&settings)?;
    session.extend(parameters.clone());
    let choices = ConversionChoices {
        config_file: Some(CONFIG_FILE_NAME.to_owned()),
        file_choices: config.allow.keys().cloned().collect(),
        allow: config.allow,
        allow_location: None,
        strict,
        python_runtime: config.project.python_runtime,
        max_call_depth: None,
    };
    Ok((choices, session))
}
