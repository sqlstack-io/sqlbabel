//! `is_name_column`: whether a column of the rows an effect statement returned names schemas and catalogs.

use crate::constants::NAME_COLUMNS;

/// Whether `column` is one whose cells name schemas and catalogs, compared without case.
pub fn is_name_column(column: &str) -> bool {
    NAME_COLUMNS
        .iter()
        .any(|name| name.eq_ignore_ascii_case(column))
}
