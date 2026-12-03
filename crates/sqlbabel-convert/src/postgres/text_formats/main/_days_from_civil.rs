//! `days_from_civil`: the day number of the first of a month, as the template readers count dates.

use crate::postgres::text_formats::constants::LAST_MONTH_OF_PRIOR_YEAR;

/// The days from 1970-01-01 to the first of `month` in `year`, years counted as DuckDB counts them, 0 for 1 BC.
pub(in crate::postgres) fn days_from_civil(year: i64, month: i64) -> i64 {
    let year = if month <= LAST_MONTH_OF_PRIOR_YEAR {
        year - 1
    } else {
        year
    };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}
