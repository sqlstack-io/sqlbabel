//! Replay an effect with at most one disposable input.

use duckdb::Connection;

use crate::replay::_helpers::effect_statements::{read_probes, run_statement};
use crate::replay::models::{EffectReplay, ReplaySettings, ReplayedStatement};

/// Only a disposable copy of the verified fixture may be visible to the script.
pub(crate) fn replay_with_input(
    (setup, statements): (&[String], &[String]),
    (initial, final_state): (&[String], &[String]),
    settings: &ReplaySettings,
    input: Option<&tempfile::NamedTempFile>,
) -> Result<EffectReplay, String> {
    let connection = Connection::open_in_memory().map_err(|error| error.to_string())?;
    if let Some(file) = input {
        let path = file.path().to_str().ok_or("invalid temporary file path")?;
        connection
            .execute("SET allowed_paths = [?]", [path])
            .map_err(|error| error.to_string())?;
    }
    connection
        .execute_batch(&format!(
            "SET enable_external_access = false; SET TimeZone = '{}'; \
             SET default_null_order = '{}'; SET threads = 1;",
            settings.time_zone.replace('\'', "''"),
            settings.null_order.replace('\'', "''")
        ))
        .map_err(|error| error.to_string())?;
    for statement in setup {
        connection
            .execute_batch(statement)
            .map_err(|error| format!("the setup statement `{statement}` failed: {error}"))?;
    }
    let before = read_probes(&connection, initial)?;
    let (outcomes, returned): (Vec<ReplayedStatement>, Vec<_>) = statements
        .iter()
        .map(|statement| run_statement(&connection, statement))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .unzip();
    let after = read_probes(&connection, final_state)?;
    Ok(EffectReplay {
        outcomes,
        before,
        after,
        returned,
    })
}
