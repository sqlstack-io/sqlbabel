//! `native_module`: the `sqlbabel._native` module the `sqlbabel` package wraps.

use pyo3::types::{PyModule, PyModuleMethods};
use pyo3::{Bound, PyResult, pymodule, wrap_pyfunction};

use crate::bindings::_helpers::check_json::check_json;
use crate::bindings::_helpers::convert_json::convert_json;
use crate::bindings::_helpers::convert_open_input::convert_open_input;
use crate::bindings::_helpers::function_json::convert_function_json;
use crate::bindings::_helpers::proof_directory::active_proof;

/// Adds the module's functions and its version.
#[pymodule(name = "_native")]
pub fn native_module(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(check_json, module)?)?;
    module.add_function(wrap_pyfunction!(convert_json, module)?)?;
    module.add_function(wrap_pyfunction!(convert_function_json, module)?)?;
    module.add_function(wrap_pyfunction!(convert_open_input, module)?)?;
    module.add_function(wrap_pyfunction!(active_proof, module)?)?;
    module.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
