//! `civil_from_days`: the year, month and day of a day number, as the template readers write dates.

use crate::postgres::text_formats::constants::{LAST_MONTH_OF_PRIOR_YEAR, MONTHS_FROM_MARCH};

/// The year, month and day of the day `days` after 1970-01-01.
pub(in crate::postgres) fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days - era * 146_097;
    let year_of_era = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < MONTHS_FROM_MARCH {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= LAST_MONTH_OF_PRIOR_YEAR);
    (year, month, day)
}
