//! The PostgreSQL policy text and the known differences its conversions name in plain English.

use crate::known_differences::models::KnownDifference;
use crate::policy::models::DivergenceFailure;

/// The PostgreSQL policy, compiled in for the known differences its conversions rely on.
pub const POLICY_TEXT: &str = include_str!("../../policy-postgres.toml");

/// The divergences of `policy-postgres.toml` that `convert` and `explain` describe in plain English.
pub const KNOWN_DIFFERENCES: &[KnownDifference] = &[
    KnownDifference {
        name: "postgres_session_zone_utc",
        title: "Results that depend on the session time zone need UTC",
        differs: "Converted SQL matches PostgreSQL only when both sessions use UTC. Some results \
                  depend on the session time zone.",
        details: Some(
            "These are a timestamp or time with time zone, or a range of them, read, written or \
             compared beside a date or a timestamp without a time zone; timestamp text without \
             an offset read as one; AT LOCAL; now, current_date, current_time, current_timestamp, \
             localtime, localtimestamp and age of one timestamp; current_setting('TimeZone'); and SET, RESET, SHOW and \
             set_config of the time zone, RESET ALL and DISCARD ALL.",
        ),
        fine_when: "Both the PostgreSQL and the DuckDB session use UTC.",
        wrong_when: "Either session uses another time zone: such results come out different, with \
                     no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "postgres_session_zone_set",
        title: "A script that sets a time zone other than UTC can read fields in UTC",
        differs: "After a script sets PostgreSQL's time zone to a zone other than UTC, extract, \
                  date_part and to_char of a timestamp with time zone still read its fields in \
                  UTC.",
        details: None,
        fine_when: "The script sets no zone other than UTC, or reads no such field after it does.",
        wrong_when: "The script reads such a field after setting another zone: the field comes \
                     out in UTC, with no error.",
        failure: DivergenceFailure::Value,
    },
];
