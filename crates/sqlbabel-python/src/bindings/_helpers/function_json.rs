//! `convert_function_json`: what `sqlbabel function` reports for a SQL function's body, with the rendered diagnostics.

use pyo3::exceptions::PyValueError;
use pyo3::{PyResult, pyfunction};
use serde_json::{Value, json};
use sqlbabel::cli::main::function_report::function_report;
use sqlbabel::cli::models::{RefusedBody, SourceDialect, TargetDialect};
use sqlbabel_diagnostics::diagnostics::main::render_diagnostics::render_diagnostics;

use crate::bindings::_helpers::convert_json::{pairs, policy_arguments, request_schema};
use crate::bindings::models::{ConvertRequest, Rendered};

/// The function report of `body`, the SQL function `name`'s, under the JSON `request`; `ValueError` where the command exits 2.
#[pyfunction]
pub(crate) fn convert_function_json(
    name: &str,
    body: &str,
    request: &str,
    path: &str,
) -> PyResult<String> {
    let request: ConvertRequest =
        serde_json::from_str(request).map_err(|error| PyValueError::new_err(error.to_string()))?;
    if request.dialect != SourceDialect::Snowflake || request.target != TargetDialect::Duckdb {
        return Err(PyValueError::new_err(
            "convert_function converts Snowflake function bodies into DuckDB macros",
        ));
    }
    if request.view || !request.bindings.is_empty() {
        return Err(PyValueError::new_err(
            "convert_function takes no bindings or view: they apply to queries, not function bodies",
        ));
    }
    let schema = request_schema(request.schema.as_ref())?;
    let conversion = policy_arguments(&request)?;
    let session = pairs(request.session);
    let verified = pairs(request.verified_overrides);
    let report = function_report(
        (&conversion, schema.as_ref(), &session),
        (
            request.overrides.as_deref(),
            &verified,
            request.no_bind_check,
        ),
        (name, body),
    )
    .map_err(PyValueError::new_err)?;
    let (report, rendered) = match report {
        Ok(converted) => {
            let mut report: Value = serde_json::to_value(&converted)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            if let Value::Object(fields) = &mut report {
                fields.insert("converted".to_owned(), Value::Bool(true));
                fields.insert("name".to_owned(), Value::String(name.to_owned()));
                fields.insert("refusals".to_owned(), json!([]));
            }
            (report, String::new())
        }
        Err(RefusedBody { body, diagnostics }) => (
            json!({"converted": false, "name": name, "refusals": diagnostics}),
            render_diagnostics(&diagnostics, &body, path),
        ),
    };
    serde_json::to_string(&Rendered { report, rendered })
        .map_err(|error| PyValueError::new_err(error.to_string()))
}
