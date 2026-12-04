//! `holds_facts`: whether rows an effect statement returned hold facts a receipt writes as `case_fact_row` does.

use crate::results::_helpers::facts::is_fact_column;

/// Whether any of `columns` is a fact text column or a fact row's value column, compared without case.
pub fn holds_facts(columns: &[&str]) -> bool {
    columns.iter().any(|column| is_fact_column(column))
}
