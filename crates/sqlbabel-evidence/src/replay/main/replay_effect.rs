//! `replay_effect`: an effect case's converted setup, statements and probes in a fresh DuckDB that cannot reach outside it.

use duckdb::Connection;

use crate::replay::_helpers::effect_statements::{read_probes, run_statement};
use crate::replay::models::{EffectReplay, ReplaySettings, ReplayedStatement};

/// Setup, each probe, each statement, then each probe again, in a new single-threaded in-memory database with external access off; the error when setup or a probe fails.
pub fn replay_effect(
    (setup, statements, probes): (&[String], &[String], &[String]),
    settings: &ReplaySettings,
) -> Result<EffectReplay, String> {
    let connection = Connection::open_in_memory().map_err(|error| error.to_string())?;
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
    let before = read_probes(&connection, probes)?;
    let (outcomes, returned): (Vec<ReplayedStatement>, Vec<_>) = statements
        .iter()
        .map(|statement| run_statement(&connection, statement))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .unzip();
    let after = read_probes(&connection, probes)?;
    Ok(EffectReplay {
        outcomes,
        before,
        after,
        returned,
    })
}
