//! `replay_effect`: an effect case's converted setup, statements and probes in a fresh DuckDB that cannot reach outside it.

use crate::replay::main::replay_with_input::replay_with_input;
use crate::replay::models::{EffectReplay, ReplaySettings};

/// Setup, each probe, each statement, then each probe again, in a new single-threaded in-memory database with external access off; the error when setup or a probe fails.
pub fn replay_effect(
    (setup, statements, probes): (&[String], &[String], &[String]),
    settings: &ReplaySettings,
) -> Result<EffectReplay, String> {
    replay_with_input((setup, statements), (probes, probes), settings, None)
}
