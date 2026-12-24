//! `weekday_shift`: the date one to seven days from `date` that falls on a named weekday.

use crate::temporal::constants::WEEKDAY_PREFIXES;

/// The nearest date strictly past `date` in `direction` (`+` or `-`) on the weekday `day` names.
pub fn weekday_shift(date: &str, day: &str, direction: &str, invalid: &str) -> String {
    format!(
        "list_transform([struct_pack(d := {date}, w := lower(left(ltrim({day}), 2)))], lambda a: \
        CASE WHEN a['d'] IS NULL OR a['w'] IS NULL THEN NULL ELSE a['d'] {direction} CAST(1 + \
        ((6 {direction} (coalesce(list_position({WEEKDAY_PREFIXES}, a['w']), {invalid}) - isodow(a['d']))) % 7) AS INTEGER) END)[1]"
    )
}
