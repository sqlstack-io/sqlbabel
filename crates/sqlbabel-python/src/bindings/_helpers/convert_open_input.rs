//! `_convert_open_input`: `convert_json` with every DuckDB writer translating closed inputs as any rows of their types.

use pyo3::{PyResult, pyfunction};
use sqlbabel_convert::duckdb::conversion::main::open_input::open_input;

use crate::bindings::_helpers::convert_json::convert_json;

/// The convert report of `sql` under the JSON `request`, as `convert_json` gives it, from writers that read no value, nullness, order or size of the query's closed inputs. Private: the route report measures open-input credit with it.
#[pyfunction(name = "_convert_open_input")]
pub(crate) fn convert_open_input(sql: &str, request: &str, path: &str) -> PyResult<String> {
    open_input(|| convert_json(sql, request, path))
}
