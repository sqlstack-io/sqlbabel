//! The PostgreSQL policy text and the known differences its conversions name in plain English.

use crate::known_differences::models::KnownDifference;
use crate::policy::models::DivergenceFailure;

/// The PostgreSQL policy, compiled in for the known differences its conversions rely on.
pub const POLICY_TEXT: &str = include_str!("../../policy-postgres.toml");

/// The divergences of `policy-postgres.toml` that `convert` and `explain` describe in plain English.
pub const KNOWN_DIFFERENCES: &[KnownDifference] = &[KnownDifference {
    name: "postgres_session_zone_utc",
    title: "Results that depend on the session time zone need UTC",
    differs: "Converted SQL matches PostgreSQL only when both sessions use UTC. Some results \
                  depend on the session time zone.",
    details: Some(
        "These are a timestamp or time with time zone, or a range of them, read, written or \
             compared beside a date or a timestamp without a time zone; timestamp text without \
             an offset read as one; AT LOCAL; now, current_date, current_time, current_timestamp, \
             localtime and localtimestamp; current_setting('TimeZone'); and SET, RESET, SHOW and \
             set_config of the time zone, RESET ALL and DISCARD ALL.",
    ),
    fine_when: "Both the PostgreSQL and the DuckDB session use UTC.",
    wrong_when: "Either session uses another time zone: such results come out different, with \
                     no error.",
    failure: DivergenceFailure::Value,
}];
