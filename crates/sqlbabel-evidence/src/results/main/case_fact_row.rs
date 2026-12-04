//! `case_fact_row`: one row of the facts a `DESCRIBE` of a schema, catalog or function, `SHOW TABLE EXTENDED` or `SHOW CREATE TABLE` returned, written as a receipt writes it.

use crate::results::_helpers::facts::fact_row;

/// `row` of `columns` with each fact cell written as a receipt writes it: a listed fact's value as `LISTED_FACT_KEYS` names it, in a fact row or a `Key: value` line of a fact text, and in a fact text every whole word `names` maps as its case name; every other cell unchanged.
pub fn case_fact_row(
    columns: &[&str],
    row: &[Option<String>],
    names: &[(&str, &str)],
) -> Vec<Option<String>> {
    fact_row(columns, row, names)
}
