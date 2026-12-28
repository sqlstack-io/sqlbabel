//! Share the proof checker's revision selection with offline scoring.

use std::path::PathBuf;

use pyo3::exceptions::PyValueError;
use pyo3::{PyResult, pyfunction};
use sqlbabel_evidence::steps::main::proof_directory::proof_directory;

/// Resolve the active receipt, rejecting a broken revision rather than using an older proof.
#[pyfunction(name = "_proof_directory")]
pub(crate) fn active_proof(root: PathBuf, step: &str, writer: &str) -> PyResult<PathBuf> {
    proof_directory(&root, step, writer).map_err(PyValueError::new_err)
}
