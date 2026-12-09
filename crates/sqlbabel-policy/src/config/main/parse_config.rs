//! `parse_config`: a user's `sqlbabel.toml` text, checked against the dialects' policies.

use crate::config::constants::ALLOW_TABLE;
use crate::config::main::check_allow::check_allow;
use crate::config::models::UserConfig;
use crate::policy::models::Policy;

/// The configuration `text` holds, whose `[allow]` may name any known difference of `policies`.
pub fn parse_config(text: &str, policies: &[&Policy]) -> Result<UserConfig, String> {
    let config: UserConfig =
        toml::from_str(text).map_err(|error| match text.contains("[divergences.") {
            true => format!(
                "{error}\nthis is a sqlbabel.toml from before 0.4: list each known difference as \
             `name = true` or `false` under [{ALLOW_TABLE}]; `sqlbabel explain --differences` \
             lists them"
            ),
            false => error.to_string(),
        })?;
    check_allow(
        &config.allow,
        policies,
        (
            &format!("[{ALLOW_TABLE}]"),
            "set python_runtime = true under [project] when a Python runtime registers the \
             project's functions",
        ),
    )?;
    Ok(config)
}
